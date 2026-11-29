use std::{
    cell::{Cell, RefCell},
    num::NonZeroU64,
    path::{Path, PathBuf},
    time::Duration,
};
use yuauy_wallpaper::{
    app_state::{ImageSourceEvent, ImageSourceStatus, NoImagesRecovery},
    error::AppError,
    image_queue::ImageQueue,
    platform::{FileCatalog, TotalUsageSampler, UsageMetric, UsageReading},
};

const INTERVAL: NonZeroU64 = NonZeroU64::new(30).unwrap();

struct Catalog<'a> {
    paths: &'a RefCell<Vec<PathBuf>>,
    scans: Vec<Vec<PathBuf>>,
}
impl FileCatalog for Catalog<'_> {
    fn list_paths(&mut self, folders: &[PathBuf]) -> Result<Vec<PathBuf>, &'static str> {
        self.scans.push(folders.to_vec());
        Ok(self.paths.borrow().clone())
    }
}

#[derive(Default)]
struct RecordingEffects {
    draws: usize,
    usage_reads: usize,
}
impl TotalUsageSampler for RecordingEffects {
    fn sample(&mut self, _: UsageMetric, _: Duration) -> UsageReading {
        self.usage_reads += 1;
        UsageReading::Unknown
    }
}
impl RecordingEffects {
    fn dispatch(&mut self, event: Option<ImageSourceEvent>) {
        match event {
            Some(ImageSourceEvent::StartStartup) => self.draws += 1,
            Some(ImageSourceEvent::ResumeIdle | ImageSourceEvent::NoImages) | None => {}
        }
    }
}

fn seconds(value: u64) -> Duration {
    Duration::from_secs(value)
}

#[test]
fn empty_source_is_quiet_and_retries_only_once_at_each_normal_deadline() {
    let paths = RefCell::new(vec![]);
    let decodes = Cell::new(0);
    let mut queue = ImageQueue::from_seed(
        vec![],
        Catalog {
            paths: &paths,
            scans: vec![],
        },
        |_: &Path| {
            decodes.set(decodes.get() + 1);
            Ok(())
        },
        42,
    );
    let mut recovery = NoImagesRecovery::<u64>::new(INTERVAL);
    let mut effects = RecordingEffects::default();

    assert_eq!(queue.claim().unwrap_err(), AppError::NoImages);
    effects.dispatch(Some(recovery.enter_empty(seconds(0))));
    assert_eq!(recovery.status(), ImageSourceStatus::NoImages);
    assert_eq!(
        recovery.status().tray_tooltip(),
        "YUAUY Wallpaper — 沒有圖片"
    );
    assert_eq!(recovery.retry_at(), Some(seconds(30)));
    assert_eq!(queue.catalog().scans.len(), 1);
    for now in 0..30 {
        effects.dispatch(recovery.due(seconds(now), &mut queue));
    }
    assert_eq!(queue.catalog().scans.len(), 1);
    assert_eq!(
        recovery.due(seconds(30), &mut queue),
        Some(ImageSourceEvent::NoImages)
    );
    for now in 30..60 {
        effects.dispatch(recovery.due(seconds(now), &mut queue));
    }
    assert_eq!(queue.catalog().scans.len(), 2);
    assert_eq!(
        recovery.due(seconds(100), &mut queue),
        Some(ImageSourceEvent::NoImages)
    );
    effects.dispatch(recovery.due(seconds(100), &mut queue));
    assert_eq!(recovery.retry_at(), Some(seconds(130)));
    assert_eq!(queue.catalog().scans.len(), 3);
    assert_eq!(
        recovery.due(seconds(130), &mut queue),
        Some(ImageSourceEvent::NoImages)
    );
    effects.dispatch(recovery.due(seconds(130), &mut queue));
    assert_eq!(recovery.retry_at(), Some(seconds(160)));
    assert_eq!(queue.catalog().scans.len(), 4);
    assert_eq!(
        (decodes.get(), effects.draws, effects.usage_reads),
        (0, 0, 0)
    );

    paths.borrow_mut().push("new.png".into());
    assert_eq!(recovery.due(seconds(159), &mut queue), None);
    let event = recovery.due(seconds(160), &mut queue);
    assert_eq!(event, Some(ImageSourceEvent::StartStartup));
    effects.dispatch(event);
    assert_eq!(recovery.status(), ImageSourceStatus::Ready);
    assert_eq!(recovery.retry_at(), None);
    assert_eq!(queue.claim().unwrap().path, Path::new("new.png"));
    assert_eq!(queue.catalog().scans.len(), 5);
    assert_eq!(
        (decodes.get(), effects.draws, effects.usage_reads),
        (1, 1, 0)
    );
}

#[test]
fn validated_reload_scans_immediately_and_recovers_to_idle_with_last_scene() {
    let paths = RefCell::new(vec!["old.jpg".into()]);
    let mut queue = ImageQueue::from_seed(
        vec!["old".into()],
        Catalog {
            paths: &paths,
            scans: vec![],
        },
        |_: &Path| Ok(()),
        42,
    );
    let mut recovery = NoImagesRecovery::new(INTERVAL);
    let mut effects = RecordingEffects::default();
    assert_eq!(queue.claim().unwrap().generation, 1);
    recovery.record_scene(String::from("last presented scene"));

    paths.borrow_mut().clear();
    assert_eq!(queue.claim().unwrap_err(), AppError::NoImages);
    effects.dispatch(Some(recovery.enter_empty(seconds(10))));
    assert_eq!(recovery.retry_at(), Some(seconds(40)));
    assert_eq!(
        recovery.scene().map(String::as_str),
        Some("last presented scene")
    );

    let changed = NonZeroU64::new(15).unwrap();
    let event = recovery.reload(seconds(11), changed, vec!["replacement".into()], &mut queue);
    assert_eq!(event, ImageSourceEvent::NoImages);
    effects.dispatch(Some(event));
    assert_eq!(recovery.retry_at(), Some(seconds(26)));
    assert_eq!(queue.catalog().scans.len(), 3);

    paths.borrow_mut().push("replacement.png".into());
    let event = recovery.reload(seconds(12), changed, vec!["replacement".into()], &mut queue);
    assert_eq!(event, ImageSourceEvent::ResumeIdle);
    effects.dispatch(Some(event));
    assert_eq!(queue.catalog().scans[3], [PathBuf::from("replacement")]);
    assert_eq!(recovery.retry_at(), None);
    assert_eq!(recovery.status(), ImageSourceStatus::Ready);
    assert_eq!(
        recovery.scene().map(String::as_str),
        Some("last presented scene")
    );
    assert_eq!((effects.draws, effects.usage_reads), (0, 0));
    assert_eq!(queue.claim().unwrap().path, Path::new("replacement.png"));
    assert_eq!(queue.catalog().scans.len(), 4);
}
