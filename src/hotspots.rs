use serde::Serialize;

use crate::histogram::ClassHistogram;

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct ClassHotspot {
    pub class_name: String,
    pub instances: u64,
    pub bytes: u64,
    pub pct_of_heap: f64,
    pub rank_by_bytes: usize,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct HotspotGrowth {
    pub class_name: String,
    pub delta_bytes: i64,
    pub delta_instances: i64,
    pub bytes_now: u64,
    pub instances_now: u64,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct HotspotReport {
    pub pid: u32,
    pub sampled_at: chrono::DateTime<chrono::Utc>,
    pub total_bytes: u64,
    pub total_instances: u64,
    pub top_by_bytes: Vec<ClassHotspot>,
    pub growers: Vec<HotspotGrowth>,
}

pub fn from_snapshot(snap: &ClassHistogram, top: usize) -> HotspotReport {
    let mut sorted: Vec<_> = snap.entries.iter().collect();
    sorted.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| b.instances.cmp(&a.instances)));

    let top_by_bytes: Vec<ClassHotspot> = sorted
        .into_iter()
        .take(top)
        .enumerate()
        .map(|(i, e)| ClassHotspot {
            class_name: e.class_name.clone(),
            instances: e.instances,
            bytes: e.bytes,
            pct_of_heap: pct(e.bytes, snap.total_bytes),
            rank_by_bytes: i + 1,
        })
        .collect();

    HotspotReport {
        pid: snap.pid,
        sampled_at: snap.sampled_at,
        total_bytes: snap.total_bytes,
        total_instances: snap.total_instances,
        top_by_bytes,
        growers: Vec::new(),
    }
}

pub fn growth_report(prev: &ClassHistogram, curr: &ClassHistogram, top: usize) -> Vec<HotspotGrowth> {
    use std::collections::HashMap;

    let mut prev_map: HashMap<&str, &crate::histogram::HistogramEntry> = HashMap::new();
    for e in &prev.entries {
        prev_map.insert(e.class_name.as_str(), e);
    }

    let mut deltas = Vec::new();
    for e in &curr.entries {
        let (prev_bytes, prev_inst) = prev_map
            .get(e.class_name.as_str())
            .map(|p| (p.bytes as i64, p.instances as i64))
            .unwrap_or((0, 0));
        let db = e.bytes as i64 - prev_bytes;
        let di = e.instances as i64 - prev_inst;
        if db != 0 || di != 0 {
            deltas.push(HotspotGrowth {
                class_name: e.class_name.clone(),
                delta_bytes: db,
                delta_instances: di,
                bytes_now: e.bytes,
                instances_now: e.instances,
            });
        }
    }

    deltas.sort_by(|a, b| b.delta_bytes.cmp(&a.delta_bytes));
    deltas.truncate(top);
    deltas
}

fn pct(part: u64, total: u64) -> f64 {
    if total == 0 {
        0.0
    } else {
        (part as f64 / total as f64) * 100.0
    }
}