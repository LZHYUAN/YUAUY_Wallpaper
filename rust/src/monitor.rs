//! Platform-free display topology records and the preserved C# area-weighted
//! monitor-selection arithmetic. Does not enumerate Windows or draw images.
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MonitorId(String);
impl MonitorId {
    pub fn new(value: impl Into<String>) -> Result<Self, MonitorError> {
        let value = value.into();
        if value.trim().is_empty() {
            return Err(MonitorError::InvalidIdentifier);
        }
        Ok(Self(value))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorBounds {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
}
impl MonitorBounds {
    pub fn area(self) -> u64 {
        u64::from(self.width) * u64::from(self.height)
    }
    pub fn center(self) -> (i64, i64) {
        // Width and height are positive integers in the legacy C# source.
        (
            i64::from(self.left) + i64::from(self.width / 2),
            i64::from(self.top) + i64::from(self.height / 2),
        )
    }
    pub fn right(self) -> i64 {
        i64::from(self.left) + i64::from(self.width)
    }
    pub fn bottom(self) -> i64 {
        i64::from(self.top) + i64::from(self.height)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceLifetime {
    Unbound,
    Attached { generation: u64 },
    Lost { generation: u64 },
    Released,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorRecord {
    pub id: MonitorId,
    pub bounds: MonitorBounds,
    pub surface: SurfaceLifetime,
}
impl MonitorRecord {
    pub fn new(id: MonitorId, bounds: MonitorBounds) -> Self {
        Self {
            id,
            bounds,
            surface: SurfaceLifetime::Unbound,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonitorError {
    EmptyTopology,
    InvalidIdentifier,
    InvalidGeometry,
    DuplicateIdentifier,
    InvalidDraw,
    SelectionUnavailable,
    UnknownMonitor,
}

#[derive(Debug, Clone)]
pub struct MonitorTopology {
    records: Vec<MonitorRecord>,
}
impl MonitorTopology {
    /// An explicit snapshot with every output disconnected.
    pub fn empty() -> Self {
        Self {
            records: Vec::new(),
        }
    }

    pub fn new(records: Vec<MonitorRecord>) -> Result<Self, MonitorError> {
        if records.is_empty() {
            return Err(MonitorError::EmptyTopology);
        }
        let mut names = HashSet::new();
        for record in &records {
            if record.bounds.width == 0 || record.bounds.height == 0 {
                return Err(MonitorError::InvalidGeometry);
            }
            if !names.insert(record.id.as_str()) {
                return Err(MonitorError::DuplicateIdentifier);
            }
        }
        Ok(Self { records })
    }
    pub fn records(&self) -> &[MonitorRecord] {
        &self.records
    }
    pub fn records_mut(&mut self) -> &mut [MonitorRecord] {
        &mut self.records
    }

    /// Returns the virtual desktop extent (left,top,right,bottom). Use wide
    /// intermediate integers so displays left/above primary remain representable.
    pub fn virtual_bounds(&self) -> (i64, i64, i64, i64) {
        if self.records.is_empty() {
            return (0, 0, 0, 0);
        }
        let mut left = i64::MAX;
        let mut top = i64::MAX;
        let mut right = i64::MIN;
        let mut bottom = i64::MIN;
        for m in &self.records {
            left = left.min(i64::from(m.bounds.left));
            top = top.min(i64::from(m.bounds.top));
            right = right.max(m.bounds.right());
            bottom = bottom.max(m.bounds.bottom());
        }
        (left, top, right, bottom)
    }

    /// Preserve normal C# behavior: area=width*height in double, normalize by
    /// total, subtract each monitor's weight from NextDouble, break on <=0.
    /// The draw is supplied by the caller to keep randomness/testability separate.
    pub fn choose_index(&self, draw: f64) -> Result<usize, MonitorError> {
        if self.records.is_empty() {
            return Err(MonitorError::EmptyTopology);
        }
        if !draw.is_finite() || !(0.0..1.0).contains(&draw) {
            return Err(MonitorError::InvalidDraw);
        }
        let total = self
            .records
            .iter()
            .map(|m| m.bounds.area() as f64)
            .sum::<f64>();
        let mut remaining = draw;
        for (i, m) in self.records.iter().enumerate() {
            remaining -= (m.bounds.area() as f64) / total;
            if remaining <= 0.0 {
                return Ok(i);
            }
        }
        // The historical C# code would index past AllScreens here if the sum
        // rounded below draw. Report explicitly rather than crash or skew weight.
        Err(MonitorError::SelectionUnavailable)
    }

    /// Match displays by ID across renumbering and resizes. Return removals
    /// first so the caller can release obsolete surfaces before creating new ones.
    pub(crate) fn reconcile(&mut self, mut next: MonitorTopology) -> Vec<SurfaceChange> {
        let mut changes = Vec::new();
        for previous in self.records() {
            if !next
                .records()
                .iter()
                .any(|current| current.id == previous.id)
            {
                changes.push(SurfaceChange::Remove(previous.clone()));
            }
        }

        for current in next.records_mut() {
            let previous = self.records().iter().find(|old| old.id == current.id);
            match previous {
                Some(previous) if previous.bounds == current.bounds => {
                    current.surface = previous.surface;
                }
                Some(previous) => {
                    current.surface = SurfaceLifetime::Unbound;
                    changes.push(SurfaceChange::Recreate {
                        previous: previous.clone(),
                        current: current.clone(),
                    });
                }
                None => {
                    current.surface = SurfaceLifetime::Unbound;
                    changes.push(SurfaceChange::Add(current.clone()));
                }
            }
        }

        *self = next;
        changes
    }
}

/// Native surface work implied by a validated topology change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SurfaceChange {
    Remove(MonitorRecord),
    Recreate {
        previous: MonitorRecord,
        current: MonitorRecord,
    },
    Add(MonitorRecord),
}

/// One retained logical scene per stable monitor identity. The scene can hold
/// image IDs and placements without holding native surfaces or decoded pixels.
#[derive(Debug, Clone)]
pub struct MonitorScenes<T> {
    topology: MonitorTopology,
    scenes: HashMap<MonitorId, T>,
}

impl<T> MonitorScenes<T> {
    pub fn new(topology: MonitorTopology) -> Self {
        Self {
            topology,
            scenes: HashMap::new(),
        }
    }

    pub fn topology(&self) -> &MonitorTopology {
        &self.topology
    }

    pub fn get(&self, id: &MonitorId) -> Option<&T> {
        self.scenes.get(id)
    }

    pub(crate) fn get_mut(&mut self, id: &MonitorId) -> Option<&mut T> {
        self.scenes.get_mut(id)
    }

    pub(crate) fn iter_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.scenes.values_mut()
    }

    /// Commit a successfully composed scene for the selected output.
    pub fn replace(&mut self, id: &MonitorId, scene: T) -> Result<Option<T>, MonitorError> {
        if !self
            .topology
            .records()
            .iter()
            .any(|record| record.id == *id)
        {
            return Err(MonitorError::UnknownMonitor);
        }
        Ok(self.scenes.insert(id.clone(), scene))
    }

    pub fn surface_mut(&mut self, id: &MonitorId) -> Option<&mut SurfaceLifetime> {
        self.topology
            .records_mut()
            .iter_mut()
            .find(|record| record.id == *id)
            .map(|record| &mut record.surface)
    }

    /// Match displays by ID across renumbering and resizes and drop removed scenes.
    pub fn reconcile(&mut self, next: MonitorTopology) -> Vec<SurfaceChange> {
        let changes = self.topology.reconcile(next);
        for change in &changes {
            if let SurfaceChange::Remove(record) = change {
                self.scenes.remove(&record.id);
            }
        }
        changes
    }
}
