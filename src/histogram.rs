use std::time::SystemTime;

use anyhow::{bail, Result};
use regex::Regex;
use serde::Serialize;

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct HistogramEntry {
    pub rank: u32,
    pub instances: u64,
    pub bytes: u64,
    pub class_name: String,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct ClassHistogram {
    pub pid: u32,
    pub sampled_at: chrono::DateTime<chrono::Utc>,
    pub entries: Vec<HistogramEntry>,
    pub total_instances: u64,
    pub total_bytes: u64,
}

pub fn parse_class_histogram(pid: u32, raw: &str) -> Result<ClassHistogram> {
    let line_re = Regex::new(r"^\s*(\d+):\s+(\d+)\s+(\d+)\s+(.+?)\s*$").unwrap();
    let mut entries = Vec::new();

    for line in raw.lines() {
        let line = line.trim_end();
        if line.is_empty()
            || line.ends_with(':')
            || line.contains("#instances")
            || line.starts_with("---")
            || line.starts_with("Total")
        {
            continue;
        }
        if let Some(cap) = line_re.captures(line) {
            entries.push(HistogramEntry {
                rank: cap[1].parse()?,
                instances: cap[2].parse()?,
                bytes: cap[3].parse()?,
                class_name: cap[4].trim().to_string(),
            });
        }
    }

    if entries.is_empty() {
        bail!(
            "no histogram rows parsed; is this a HotSpot/OpenJDK JVM?\n---\n{raw}"
        );
    }

    let total_instances: u64 = entries.iter().map(|e| e.instances).sum();
    let total_bytes: u64 = entries.iter().map(|e| e.bytes).sum();

    Ok(ClassHistogram {
        pid,
        sampled_at: SystemTime::now().into(),
        entries,
        total_instances,
        total_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

  #[test]
  fn parses_hotspot_histogram() {
    let raw = r#"41959:
 num     #instances         #bytes  class name (module)
-------------------------------------------------------
   1:        165364      148930832  [B (java.base@25.0.4.1)
   2:         18748        3584704  [Ljdk.internal.vm.FillerElement; (java.base@25.0.4.1)
"#;
    let snap = parse_class_histogram(41959, raw).unwrap();
    assert_eq!(snap.entries.len(), 2);
    assert_eq!(snap.entries[0].class_name, "[B (java.base@25.0.4.1)");
    assert_eq!(snap.entries[0].bytes, 148930832);
  }
}