use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};
use yuauy_wallpaper::{
    image_queue::{ImageClaim, ImageQueue},
    platform::FileCatalog,
    render::image_decode::ImageDecodeError,
};

struct Catalog {
    paths: Vec<PathBuf>,
    scans: usize,
}
impl FileCatalog for Catalog {
    fn list_paths(&mut self, _: &[PathBuf]) -> Result<Vec<PathBuf>, &'static str> {
        self.scans += 1;
        // Vary enumeration order on each scan.
        self.paths.reverse();
        Ok(self.paths.clone())
    }
}

fn sequence(count: usize, seed: u64, reverse: bool) -> Vec<(u64, PathBuf)> {
    let mut paths: Vec<_> = (0..count).map(|i| format!("{i}.jpg").into()).collect();
    if reverse {
        paths.reverse();
    }
    let mut queue = ImageQueue::from_seed(
        vec![],
        Catalog { paths, scans: 0 },
        |path: &Path| Ok::<_, ImageDecodeError>(path.to_owned()),
        seed,
    );
    let mut claims = Vec::new();
    for round in 1..=3 {
        let mut seen = BTreeSet::new();
        for _ in 0..count {
            let claim = queue.claim().unwrap();
            assert_eq!(claim.generation, round);
            assert_eq!(claim.path, claim.image);
            assert!(seen.insert(claim.path.clone()));
            assert_eq!(queue.catalog().scans as u64, round);
            claims.push((claim.generation, claim.path));
        }
        assert_eq!(seen.len(), count);
    }
    claims
}

#[test]
fn seeded_global_rounds_cover_1_3_11_22_paths() {
    for count in [1, 3, 11, 22] {
        assert_eq!(sequence(count, 42, false), sequence(count, 42, true));
    }
    assert_ne!(sequence(22, 42, false), sequence(22, 43, false));
}

#[derive(Default)]
struct RecordingCompositor(Vec<(usize, usize, u64, PathBuf)>);
impl RecordingCompositor {
    fn record(&mut self, monitor: usize, layer: usize, claim: ImageClaim<()>) {
        self.0.push((monitor, layer, claim.generation, claim.path));
    }
}

#[test]
fn startup_records_eleven_claims_per_monitor_from_one_shared_queue() {
    for (count, monitors) in [(1, 1), (1, 2), (3, 2), (22, 2)] {
        let mut queue = ImageQueue::from_seed(
            vec![],
            Catalog {
                paths: (0..count).map(|i| format!("{i}.png").into()).collect(),
                scans: 0,
            },
            |_: &Path| Ok(()),
            42,
        );
        let mut compositor = RecordingCompositor::default();
        for monitor in 0..monitors {
            for layer in 0..11 {
                compositor.record(monitor, layer, queue.claim().unwrap());
            }
        }
        assert_eq!(compositor.0.len(), monitors * 11);
        let mut seen = BTreeSet::new();
        for (i, (monitor, layer, generation, path)) in compositor.0.iter().enumerate() {
            assert_eq!((*monitor, *layer), (i / 11, i % 11));
            assert_eq!(*generation, (i / count + 1) as u64);
            assert!(seen.insert((*generation, path)));
        }
        assert_eq!(queue.catalog().scans, (monitors * 11).div_ceil(count));
    }
}

#[test]
fn simultaneous_monitor_requests_can_use_one_serialized_queue() {
    let queue = std::sync::Mutex::new(ImageQueue::from_seed(
        vec![],
        Catalog {
            paths: (0..22).map(|i| format!("{i}.jpeg").into()).collect(),
            scans: 0,
        },
        |_: &Path| Ok(()),
        42,
    ));
    std::thread::scope(|scope| {
        let claim_batch = || {
            (0..11)
                .map(|_| {
                    let claim = queue.lock().unwrap().claim().unwrap();
                    assert_eq!(claim.generation, 1);
                    claim.path
                })
                .collect::<Vec<_>>()
        };
        let a = scope.spawn(claim_batch);
        let b = scope.spawn(claim_batch);
        let paths: BTreeSet<_> = a
            .join()
            .unwrap()
            .into_iter()
            .chain(b.join().unwrap())
            .collect();
        assert_eq!(paths.len(), 22);
    });
    assert_eq!(queue.into_inner().unwrap().catalog().scans, 1);
}
