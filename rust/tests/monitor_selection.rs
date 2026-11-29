use serde::Deserialize;
use yuauy_wallpaper::monitor::{
    MonitorBounds, MonitorId, MonitorRecord, MonitorScenes, MonitorTopology, SurfaceChange,
    SurfaceLifetime,
};

fn monitor(id: &str, left: i32, top: i32, width: u32, height: u32) -> MonitorRecord {
    MonitorRecord::new(
        MonitorId::new(id).unwrap(),
        MonitorBounds {
            left,
            top,
            width,
            height,
        },
    )
}

#[derive(Deserialize)]
struct Reference {
    monitor_weight_cases: Vec<WeightCase>,
}

#[derive(Deserialize)]
struct WeightCase {
    monitors: Vec<[u32; 2]>,
    selections: Vec<Selection>,
}

#[derive(Deserialize)]
struct Selection {
    draw: f64,
    index: usize,
}

#[test]
fn area_weighted_selection_matches_all_immutable_cases() {
    let reference: Reference =
        yaml_serde::from_str(include_str!("fixtures/legacy_reference.json")).unwrap();
    for case in reference.monitor_weight_cases {
        let monitors = case
            .monitors
            .into_iter()
            .enumerate()
            .map(|(i, [width, height])| monitor(&i.to_string(), -2351, -801, width, height))
            .collect();
        let topology = MonitorTopology::new(monitors).unwrap();
        for Selection { draw, index } in case.selections {
            assert_eq!(topology.choose_index(draw), Ok(index));
        }
    }
    // Same logical desktop size at 100% and 150% DPI, represented in physical pixels.
    let left = monitor("left", -2880, -180, 2880, 1620);
    let primary = monitor("primary", 0, 0, 1920, 1080);
    assert_eq!(left.bounds.center(), (-1440, 630));
    let boundary = 9.0 / 13.0;
    let topology = MonitorTopology::new(vec![left, primary]).unwrap();
    assert_eq!(topology.choose_index(boundary), Ok(0));
    assert_eq!(topology.choose_index(boundary.next_up()), Ok(1));
}

#[test]
fn reconciliation_keeps_retained_scenes_by_id_and_invalidates_only_changed_surfaces() {
    let mut left = monitor("left", -1920, -100, 1920, 1080);
    let mut right = monitor("right", 0, 0, 2560, 1440);
    let mut removed = monitor("removed", 0, -900, 1600, 900);
    left.surface = SurfaceLifetime::Attached { generation: 1 };
    right.surface = SurfaceLifetime::Attached { generation: 2 };
    removed.surface = SurfaceLifetime::Lost { generation: 3 };
    let mut scenes = MonitorScenes::new(
        MonitorTopology::new(vec![left.clone(), right.clone(), removed.clone()]).unwrap(),
    );
    scenes
        .replace(&left.id, vec!["background", "left main"])
        .unwrap();
    scenes.replace(&right.id, vec!["right main"]).unwrap();
    scenes.replace(&removed.id, vec!["removed main"]).unwrap();
    assert_eq!(
        scenes.replace(&right.id, vec!["next right"]).unwrap(),
        Some(vec!["right main"])
    );
    assert_eq!(scenes.get(&left.id).unwrap(), &["background", "left main"]);

    let resized = monitor("left", -1600, -200, 1600, 900);
    let added = monitor("added", 2560, 0, 1920, 1080);
    let changes = scenes.reconcile(
        MonitorTopology::new(vec![right.clone(), resized.clone(), added.clone()]).unwrap(),
    );
    assert_eq!(
        changes,
        vec![
            SurfaceChange::Remove(removed.clone()),
            SurfaceChange::Recreate {
                previous: left.clone(),
                current: resized.clone()
            },
            SurfaceChange::Add(added.clone()),
        ]
    );
    assert_eq!(
        scenes.topology().records(),
        &[right.clone(), resized, added.clone()]
    );
    assert_eq!(scenes.get(&left.id).unwrap(), &["background", "left main"]);
    assert_eq!(scenes.get(&right.id).unwrap(), &["next right"]);
    assert_eq!(scenes.get(&removed.id), None);
    assert_eq!(scenes.get(&added.id), None);
    assert!(scenes.replace(&removed.id, vec!["stale frame"]).is_err());
    assert!(scenes.reconcile(scenes.topology().clone()).is_empty());
}

#[test]
fn temporarily_disconnected_topology_releases_surfaces_and_has_no_selection() {
    use yuauy_wallpaper::monitor::MonitorError;

    let display = monitor("display", -100, -100, 100, 100);
    let mut scenes = MonitorScenes::new(MonitorTopology::new(vec![display.clone()]).unwrap());
    let attached = SurfaceLifetime::Attached { generation: 1 };
    *scenes.surface_mut(&display.id).unwrap() = attached;
    scenes.replace(&display.id, "previous").unwrap();

    let changes = scenes.reconcile(MonitorTopology::empty());
    let mut previous = display.clone();
    previous.surface = attached;
    assert_eq!(changes, vec![SurfaceChange::Remove(previous)]);
    assert_eq!(scenes.topology().virtual_bounds(), (0, 0, 0, 0));
    assert_eq!(
        scenes.topology().choose_index(0.0),
        Err(MonitorError::EmptyTopology)
    );
    assert!(scenes.reconcile(MonitorTopology::empty()).is_empty());

    let changes = scenes.reconcile(MonitorTopology::new(vec![display.clone()]).unwrap());
    assert_eq!(changes, vec![SurfaceChange::Add(display.clone())]);
    assert_eq!(scenes.get(&display.id), None);
}
