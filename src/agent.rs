use std::io::{self, Write};
use std::path::Path;
use std::time::Duration;

use anyhow::Result;

use crate::histogram::ClassHistogram;
use crate::hotspots::{from_snapshot, growth_report, HotspotReport};
use crate::jvm;
use crate::report::{self, OutputFormat};

/// Sample the JVM once and optionally diff against a previous histogram.
pub fn sample_once(
    jcmd: &Path,
    pid: u32,
    top: usize,
    prev: Option<&ClassHistogram>,
) -> Result<(ClassHistogram, HotspotReport)> {
    let snap = jvm::class_histogram(jcmd, pid, false)?;
    let mut report = from_snapshot(&snap, top);
    if let Some(p) = prev {
        report.growers = growth_report(p, &snap, top);
    }
    Ok((snap, report))
}

pub fn run(
    jcmd: &Path,
    pid: u32,
    interval: Duration,
    top: usize,
    samples: Option<u32>,
    format: OutputFormat,
) -> Result<()> {
    let mut prev = None;
    let mut tick: u32 = 0;

    loop {
        tick += 1;
        let (snap, report) = sample_once(jcmd, pid, top, prev.as_ref())?;

        if format == OutputFormat::Text {
            // Clear screen for agent UX (ANSI)
            let _ = write!(io::stdout(), "\x1B[2J\x1B[H");
            io::stdout().flush()?;
            eprintln!(
                "jmd agent | pid={pid} | sample #{tick} | {} | ctrl+c to stop",
                snap.sampled_at.format("%Y-%m-%d %H:%M:%S UTC")
            );
        }

        report::emit_hotspots(&report, format)?;

        if let Some(max) = samples {
            if tick >= max {
                break;
            }
        }

        prev = Some(snap);
        std::thread::sleep(interval);
    }

    Ok(())
}