use std::{path::PathBuf, time::Duration};

use yuauy_wallpaper::{
    animation::startup::{StartupComposition, StartupLayer},
    monitor::{MonitorBounds, MonitorId, MonitorRecord, MonitorTopology},
};

fn topology(count: usize) -> MonitorTopology {
    let displays = [
        (
            "left",
            MonitorBounds {
                left: -1921,
                top: -101,
                width: 1921,
                height: 1081,
            },
        ),
        (
            "portrait",
            MonitorBounds {
                left: 0,
                top: -230,
                width: 1081,
                height: 1921,
            },
        ),
    ];
    MonitorTopology::new(
        displays
            .into_iter()
            .take(count)
            .map(|(id, bounds)| MonitorRecord::new(MonitorId::new(id).unwrap(), bounds))
            .collect(),
    )
    .unwrap()
}

#[test]
fn seeded_slides_are_staggered_overlapping_and_drawn_behind_each_main() {
    let topology = topology(2);
    let claim = |seed| {
        let mut ids = 0..;
        StartupComposition::claim(&topology, seed, || ids.next())
    };
    let opening = claim(37);
    assert_eq!(opening, claim(37));
    assert_ne!(opening, claim(38));

    for (index, monitor) in opening.monitors().iter().enumerate() {
        let record = &topology.records()[index];
        let (cx, cy) = record.bounds.center();
        let main = StartupLayer::Main {
            image: &index,
            center: [cx, cy],
        };
        assert_eq!(monitor.id(), &record.id);
        assert_eq!(monitor.main_layer(), main);
        assert_eq!(
            monitor.layers_at(Duration::ZERO).collect::<Vec<_>>(),
            std::slice::from_ref(&main)
        );

        let slides = monitor.slides();
        assert_eq!(slides.len(), 10);
        assert!(slides[0].delay > Duration::ZERO);
        assert!(slides.windows(2).all(|pair| pair[0].delay < pair[1].delay));
        assert!(
            slides.windows(3).any(|three| {
                three[1].delay - three[0].delay != three[2].delay - three[1].delay
            })
        );
        let overlap_time = slides[9].delay + Duration::from_millis(1);
        for slide in slides {
            assert!(overlap_time < slide.end());
            let entry = slide.rect_at(slide.delay).unwrap();
            let [x, y, width, height] = entry;
            let bounds = record.bounds;
            assert!(
                x + width <= f64::from(bounds.left)
                    || y + height <= f64::from(bounds.top)
                    || x >= bounds.right() as f64
                    || y >= bounds.bottom() as f64
            );
            let moving = slide.rect_at(overlap_time).unwrap();
            assert_ne!(moving, entry);
            assert_ne!(moving, slide.destination);
            assert_eq!(slide.rect_at(slide.end()), Some(slide.destination));
        }
        let layers = monitor.layers_at(overlap_time).collect::<Vec<_>>();
        assert!(
            layers[..10]
                .iter()
                .all(|layer| matches!(layer, StartupLayer::Background { .. }))
        );
        assert_eq!(layers[10], main);
    }
}

#[test]
fn final_tiles_cover_odd_sized_landscape_and_portrait_bounds() {
    let topology = topology(2);
    let opening = StartupComposition::claim(&topology, 18, || Some("photo"));
    for (record, monitor) in topology.records().iter().zip(opening.monitors()) {
        let bounds = record.bounds;
        let [columns, rows] = if bounds.width >= bounds.height {
            [5, 2]
        } else {
            [2, 5]
        };
        let layers = monitor.layers_at(opening.duration()).collect::<Vec<_>>();
        assert_eq!(
            layers,
            monitor
                .layers_at(opening.duration() + Duration::from_secs(60))
                .collect::<Vec<_>>()
        );
        for row in 0..rows {
            let mut expected_left = f64::from(bounds.left);
            for column in 0..columns {
                let index = row * columns + column;
                let StartupLayer::Background {
                    rect: [left, top, width, height],
                    ..
                } = layers[index]
                else {
                    panic!("background layer expected");
                };
                assert_eq!(left, expected_left);
                expected_left += width;
                let expected_top = if row == 0 {
                    f64::from(bounds.top)
                } else {
                    let previous = monitor.slides()[index - columns].destination;
                    previous[1] + previous[3]
                };
                assert_eq!(top, expected_top);
                if row == rows - 1 {
                    assert_eq!(top + height, bounds.bottom() as f64);
                }
            }
            assert_eq!(expected_left, bounds.right() as f64);
        }
    }
}

#[test]
fn one_shared_claim_supplies_11_or_22_entries_and_all_mains_are_claimed_first() {
    for count in [1, 2] {
        let mut next = 0;
        let opening = StartupComposition::claim(&topology(count), 37, || {
            let id = next;
            next += 1;
            Some(id)
        });
        assert_eq!(next, count * 11);
        for (index, monitor) in opening.monitors().iter().enumerate() {
            assert!(
                matches!(monitor.main_layer(), StartupLayer::Main { image, .. } if *image == index)
            );
            let ids: Vec<_> = monitor.slides().iter().map(|slide| slide.image).collect();
            let begin = count + index * 10;
            assert_eq!(ids, (begin..begin + 10).collect::<Vec<_>>());
        }

        // Model the provider returning the same sole path on each completed
        // cycle. The production queue's rollover is covered by US5.
        let path = PathBuf::from("only.png");
        let mut claims = 0;
        let single = StartupComposition::claim(&topology(count), 37, || {
            claims += 1;
            Some(path.clone())
        });
        assert_eq!(claims, count * 11);
        for monitor in single.monitors() {
            assert!(
                matches!(monitor.main_layer(), StartupLayer::Main { image, .. } if image == &path)
            );
            assert_eq!(monitor.slides().len(), 10);
            assert!(monitor.slides().iter().all(|slide| slide.image == path));
        }
    }
}

#[test]
fn a_missing_claim_stops_the_opening_without_placeholder_layers_or_retry() {
    for available in [0, 1, 3] {
        let mut claims = 0;
        let opening = StartupComposition::claim(&topology(2), 37, || {
            let id = claims;
            claims += 1;
            (id < available).then_some(id)
        });
        assert_eq!(claims, available + 1);
        assert_eq!(opening.monitors().len(), available.min(2));
        let layers = opening
            .monitors()
            .iter()
            .flat_map(|monitor| monitor.layers_at(opening.duration()))
            .count();
        assert_eq!(layers, available);
        assert_eq!(opening.duration().is_zero(), available <= 2);
    }
}

#[test]
fn even_tiny_valid_displays_have_ten_nonempty_background_rectangles() {
    let bounds = MonitorBounds {
        left: -3,
        top: 4,
        width: 3,
        height: 2,
    };
    let topology = MonitorTopology::new(vec![MonitorRecord::new(
        MonitorId::new("tiny").unwrap(),
        bounds,
    )])
    .unwrap();
    let opening = StartupComposition::claim(&topology, 0, || Some(()));
    let slides = opening.monitors()[0].slides();
    assert_eq!(slides.len(), 10);
    assert!(
        slides
            .iter()
            .all(|slide| slide.destination[2] > 0.0 && slide.destination[3] > 0.0)
    );
}
