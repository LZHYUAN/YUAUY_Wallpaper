use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};
use tempfile::tempdir;
use yuauy_wallpaper::{
    error::AppError,
    image_queue::{FilesystemCatalog, ImageQueue},
    platform::FileCatalog,
    render::image_decode::ImageDecodeError,
};

#[derive(Default)]
struct CountingCatalog(usize);
impl FileCatalog for CountingCatalog {
    fn list_paths(&mut self, folders: &[PathBuf]) -> Result<Vec<PathBuf>, &'static str> {
        self.0 += 1;
        FilesystemCatalog.list_paths(folders)
    }
}

fn decode(path: &Path) -> Result<(), ImageDecodeError> {
    match fs::read(path) {
        Ok(bytes) if bytes == b"good" => Ok(()),
        Ok(_) => Err(ImageDecodeError::UnsupportedFormat),
        Err(error) => Err(ImageDecodeError::Filesystem(error.kind())),
    }
}

#[test]
fn scan_filters_nonrecursively_and_deduplicates_folder_aliases() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    for name in [
        "a.JPG",
        "b.jPeG",
        "c.JFIF",
        "d.pNg",
        "x.gif",
        "y.bmp",
        "z.jpg.txt",
        "none",
    ] {
        fs::write(root.join(name), b"good").unwrap();
    }
    fs::create_dir(root.join("nested.png")).unwrap();
    fs::write(root.join("nested.png/hidden.jpg"), b"good").unwrap();
    let paths = FilesystemCatalog
        .list_paths(&[
            root.join("missing"),
            root.into(),
            root.join("."),
            root.join("a.JPG"),
        ])
        .unwrap();
    let names: BTreeSet<_> = paths
        .iter()
        .map(|p| p.file_name().unwrap().to_str().unwrap())
        .collect();
    assert_eq!(paths.len(), 4);
    assert_eq!(names, ["a.JPG", "b.jPeG", "c.JFIF", "d.pNg"].into());
}

#[test]
fn additions_wait_for_rollover_and_removed_paths_are_skipped() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    for name in ["a.jpg", "b.jpg", "c.jpg"] {
        fs::write(root.join(name), b"good").unwrap();
    }
    let mut queue =
        ImageQueue::from_seed(vec![root.into()], CountingCatalog::default(), decode, 42);
    let first = queue.claim().unwrap();
    let removed = ["a.jpg", "b.jpg", "c.jpg"]
        .into_iter()
        .find(|name| first.path.file_name().unwrap() != *name)
        .unwrap();
    fs::remove_file(root.join(removed)).unwrap();
    fs::write(root.join("added.jpg"), b"good").unwrap();
    let second = queue.claim().unwrap();
    assert_eq!(second.generation, 1);
    assert_ne!(second.path, first.path);
    assert_ne!(second.path.file_name().unwrap(), "added.jpg");
    assert_eq!(queue.catalog().0, 1);
    let names: BTreeSet<_> = (0..3)
        .map(|_| {
            let claim = queue.claim().unwrap();
            assert_eq!(claim.generation, 2);
            claim.path.file_name().unwrap().to_owned()
        })
        .collect();
    assert_eq!(queue.catalog().0, 2);
    assert!(names.contains(std::ffi::OsStr::new("added.jpg")));
    assert!(!names.contains(std::ffi::OsStr::new(removed)));
    assert_eq!(queue.skipped_count(), 1);
}

#[test]
fn bad_candidates_are_tried_once_per_round_and_empty_requires_explicit_retry() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    for name in ["a.jpg", "b.png", "c.jfif"] {
        fs::write(root.join(name), b"broken").unwrap();
    }
    let mut queue =
        ImageQueue::from_seed(vec![root.into()], CountingCatalog::default(), decode, 42);
    for _ in 0..10 {
        assert_eq!(queue.claim().unwrap_err(), AppError::NoImages);
    }
    assert_eq!((queue.catalog().0, queue.skipped_count()), (1, 3));
    assert_eq!(
        queue.last_decode_error(),
        Some(ImageDecodeError::UnsupportedFormat)
    );
    assert_eq!(queue.retry_empty().unwrap_err(), AppError::NoImages);
    assert_eq!((queue.catalog().0, queue.skipped_count()), (2, 6));
    fs::write(root.join("b.png"), b"good").unwrap();
    queue.retry_empty().unwrap();
    assert_eq!(queue.claim().unwrap().path.file_name().unwrap(), "b.png");
    assert_eq!(queue.catalog().0, 3);
}

#[test]
fn reload_discards_the_unconsumed_snapshot_and_probes_the_new_folders_once() {
    let old = tempdir().unwrap();
    let new = tempdir().unwrap();
    for name in ["a.jpg", "b.jpg"] {
        fs::write(old.path().join(name), b"good").unwrap();
    }
    fs::write(new.path().join("new.png"), b"good").unwrap();
    let mut queue = ImageQueue::from_seed(
        vec![old.path().into()],
        CountingCatalog::default(),
        decode,
        42,
    );
    assert_eq!(queue.claim().unwrap().generation, 1);
    queue.reload(vec![new.path().into()]).unwrap();
    let claim = queue.claim().unwrap();
    assert_eq!(claim.generation, 2);
    assert_eq!(
        claim.path,
        new.path().join("new.png").canonicalize().unwrap()
    );
    assert_eq!(queue.catalog().0, 2);
}
