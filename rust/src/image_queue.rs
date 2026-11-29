//! Own one queue for startup and all monitors. Mutable access serializes
//! requests on the app thread or through a caller-owned mutex.
use std::{collections::BTreeSet, fmt, fs, num::NonZeroUsize, path::PathBuf, vec::IntoIter};

use crate::{
    error::AppError,
    platform::{FileCatalog, RandomIndex, SeededRandom},
    render::image_decode::{ImageDecodeError, ImageDecoder},
};

/// Reads only the immediate children of each configured directory.
/// Canonical paths collapse overlapping folders and symlink aliases. Distinct
/// hard-link names remain distinct paths.
#[derive(Debug, Default)]
pub struct FilesystemCatalog;

impl FileCatalog for FilesystemCatalog {
    fn list_paths(&mut self, folders: &[PathBuf]) -> Result<Vec<PathBuf>, &'static str> {
        let mut directories = BTreeSet::new();
        let mut paths = BTreeSet::new();
        for folder in folders {
            let Ok(directory) = folder.canonicalize() else {
                continue;
            };
            if !directories.insert(directory.clone()) {
                continue;
            }
            let Ok(entries) = fs::read_dir(directory) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let Some(extension) = path.extension().and_then(|value| value.to_str()) else {
                    continue;
                };
                if ["jpg", "jpeg", "jfif", "png"]
                    .iter()
                    .any(|supported| extension.eq_ignore_ascii_case(supported))
                    && let Ok(identity) = path.canonicalize()
                    && identity.is_file()
                {
                    paths.insert(identity);
                }
            }
        }
        Ok(paths.into_iter().collect())
    }
}

/// A successfully decoded entry from one queue generation. Keep the path out
/// of routine diagnostics.
pub struct ImageClaim<T> {
    pub generation: u64,
    pub path: PathBuf,
    pub image: T,
}

impl<T> fmt::Debug for ImageClaim<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImageClaim")
            .field("generation", &self.generation)
            .finish_non_exhaustive()
    }
}

pub struct ImageQueue<C, D: ImageDecoder, R = SeededRandom> {
    folders: Vec<PathBuf>,
    catalog: C,
    decoder: D,
    rng: R,
    remaining: IntoIter<PathBuf>,
    generation: u64,
    found_in_cycle: bool,
    prepared: Option<ImageClaim<D::Image>>,
    skipped_count: usize,
    last_decode_error: Option<ImageDecodeError>,
}

impl<C: FileCatalog, D: ImageDecoder> ImageQueue<C, D> {
    pub fn from_seed(folders: Vec<PathBuf>, catalog: C, decoder: D, seed: u64) -> Self {
        Self::new(folders, catalog, decoder, SeededRandom::from_seed(seed))
    }
}

impl<C: FileCatalog, D: ImageDecoder, R: RandomIndex> ImageQueue<C, D, R> {
    pub fn new(folders: Vec<PathBuf>, catalog: C, decoder: D, rng: R) -> Self {
        Self {
            folders,
            catalog,
            decoder,
            rng,
            remaining: Vec::new().into_iter(),
            generation: 0,
            found_in_cycle: false,
            prepared: None,
            skipped_count: 0,
            last_decode_error: None,
        }
    }

    /// Consume the next usable image. One call can finish the current snapshot
    /// and scan at most one new snapshot. An all-failed snapshot latches
    /// NoImages until an explicit retry or reload.
    pub fn claim(&mut self) -> Result<ImageClaim<D::Image>, AppError> {
        if let Some(claim) = self.prepared.take().or_else(|| self.decode_next()) {
            return Ok(claim);
        }
        if self.generation == 0 || self.found_in_cycle {
            self.scan();
        }
        self.decode_next().ok_or(AppError::NoImages)
    }

    /// Retry an empty queue once (normally on the empty-source deadline).
    /// Preserve a live cycle if called while images are already available.
    pub fn retry_empty(&mut self) -> Result<(), AppError> {
        if self.found_in_cycle {
            return Ok(());
        }
        self.scan_and_prepare()
    }

    /// Apply already validated folders immediately. Probe availability using
    /// one scan and reserve the first usable image for the next claim.
    pub fn reload(&mut self, folders: Vec<PathBuf>) -> Result<(), AppError> {
        self.folders = folders;
        self.scan_and_prepare()
    }

    pub fn catalog(&self) -> &C {
        &self.catalog
    }

    /// Lifetime failure count and most recent redacted decode error.
    pub fn skipped_count(&self) -> usize {
        self.skipped_count
    }

    pub fn last_decode_error(&self) -> Option<ImageDecodeError> {
        self.last_decode_error
    }

    fn scan_and_prepare(&mut self) -> Result<(), AppError> {
        self.scan();
        self.prepared = self.decode_next();
        self.prepared.as_ref().map(|_| ()).ok_or(AppError::NoImages)
    }

    fn scan(&mut self) {
        let mut paths = self.catalog.list_paths(&self.folders).unwrap_or_default();
        paths.sort_unstable();
        paths.dedup();
        for last in (1..paths.len()).rev() {
            let upper = NonZeroUsize::new(last + 1).unwrap();
            paths.swap(last, self.rng.index(upper));
        }
        self.remaining = paths.into_iter();
        self.generation += 1;
        self.found_in_cycle = false;
        self.prepared = None;
    }

    fn decode_next(&mut self) -> Option<ImageClaim<D::Image>> {
        for path in self.remaining.by_ref() {
            match self.decoder.decode(&path) {
                Ok(image) => {
                    self.found_in_cycle = true;
                    return Some(ImageClaim {
                        generation: self.generation,
                        path,
                        image,
                    });
                }
                Err(error) => {
                    self.skipped_count = self.skipped_count.saturating_add(1);
                    self.last_decode_error = Some(error);
                }
            }
        }
        None
    }
}
