use std::path::PathBuf;

use crate::{
    image_queue::{ImageClaim, ImageQueue},
    platform::{FileCatalog, RandomIndex},
    render::image_decode::ImageDecoder,
    scheduler::{ImageAvailability, ImageSource},
};

/// Map a normal deadline to an empty retry and a validated reload to a
/// replacement snapshot. Both operations use the same queue instance.
pub(super) struct QueueSource<'a, C, D: ImageDecoder, R> {
    pub queue: &'a mut ImageQueue<C, D, R>,
    pub reload_folders: Option<Vec<PathBuf>>,
}

impl<C: FileCatalog, D: ImageDecoder, R: RandomIndex> ImageSource for QueueSource<'_, C, D, R> {
    type Image = ImageClaim<D::Image>;

    fn claim(&mut self) -> Option<Self::Image> {
        self.queue.claim().ok()
    }

    fn rescan(&mut self) -> ImageAvailability {
        let result = match self.reload_folders.take() {
            Some(folders) => self.queue.reload(folders),
            None => self.queue.retry_empty(),
        };
        if result.is_ok() {
            ImageAvailability::Available
        } else {
            ImageAvailability::Empty
        }
    }
}
