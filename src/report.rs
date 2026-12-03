use std::io::{self, Write};

use anyhow::Result;
use clap::ValueEnum;
use comfy_table::{ContentArrangement, Table, presets::UTF8_FULL};

use crate::heap::HeapAnalysis;
use crate::hotspots::HotspotReport;
use crate::histogram::ClassHistogram;
use crate::jvm::JavaProcess;

#[derive(Clone, Copy, Debug, ValueEnum, PartialEq, Eq)]
pub enum OutputFormat {
    Text,
    Json,
    Csv,
}

pub fn emit_process_list(procs: &[JavaProcess], format: OutputFormat) -> Result<()> {
    match format {
        OutputFormat::Json => writeln!(io::stdout(), "{}", serde_json::to_string_pretty(procs)?)?,
        OutputFormat::Csv => {
            writeln!(io::stdout(), "pid,main_class,cmdline")?;
            for p in procs {
                writeln!(
                    io::stdout(),
                    "{},{},\"{}\"",
                    p.pid,
                    csv_escape(&p.main_class),
                    csv_escape(&p.cmdline)
                )?;
            }
        }
        OutputFormat::Text => {
            let mut table = Table::new();
            table.load_preset(UTF8_FULL);
            table.set_content_arrangement(ContentArrangement::Dynamic);
            table.set_header(vec!["PID", "Main class", "Command line"]);
            for p in procs {
                table.add_row(vec![p.pid.to_string(), p.main_class.clone(), p.cmdline.clone()]);
            }
            println!("{table}");
        }
    }
    Ok(())
}

pub fn emit_heap_info(raw: &str, format: OutputFormat) -> Result<()> {
    match format {
        OutputFormat::Json => {
            let v = serde_json::json!({ "raw": raw });
            writeln!(io::stdout(), "{}", serde_json::to_string_pretty(&v)?)?;
        }
        OutputFormat::Csv => writeln!(io::stdout(), "{}", csv_escape(raw))?,
        OutputFormat::Text => print!("{raw}"),
    }
    Ok(())
}

pub fn emit_histogram(snap: &ClassHistogram, format: OutputFormat) -> Result<()> {
    match format {
        OutputFormat::Json => writeln!(io::stdout(), "{}", serde_json::to_string_pretty(snap)?)?,
        OutputFormat::Csv => {
            writeln!(io::stdout(), "rank,instances,bytes,class_name")?;
            for e in &snap.entries {
                writeln!(
                    io::stdout(),
                    "{},{},{},\"{}\"",
                    e.rank,
                    e.instances,
                    e.bytes,
                    csv_escape(&e.class_name)
                )?;
            }
        }
        OutputFormat::Text => {
            let mut table = Table::new();
            table.load_preset(UTF8_FULL);
            table.set_header(vec!["#", "Instances", "Bytes", "Class"]);
            for e in snap.entries.iter().take(50) {
                table.add_row(vec![
                    e.rank.to_string(),
                    e.instances.to_string(),
                    format_bytes(e.bytes),
                    e.class_name.clone(),
                ]);
            }
            println!(
                "PID {} | instances={} | heap-bytes={} | showing top 50",
                snap.pid,
                snap.total_instances,
                format_bytes(snap.total_bytes)
            );
            println!("{table}");
        }
    }
    Ok(())
}

pub fn emit_hotspots(report: &HotspotReport, format: OutputFormat) -> Result<()> {
    match format {
        OutputFormat::Json => writeln!(io::stdout(), "{}", serde_json::to_string_pretty(report)?)?,
        OutputFormat::Csv => {
            writeln!(io::stdout(), "section,rank,class_name,instances,bytes,pct_or_delta")?;
            for h in &report.top_by_bytes {
                writeln!(
                    io::stdout(),
                    "top,{},{},{},{},{}",
                    h.rank_by_bytes,
                    csv_escape(&h.class_name),
                    h.instances,
                    h.bytes,
                    format!("{:.2}", h.pct_of_heap)
                )?;
            }
            for (i, g) in report.growers.iter().enumerate() {
                writeln!(
                    io::stdout(),
                    "growth,{},\"{}\",{},{},{}",
                    i + 1,
                    csv_escape(&g.class_name),
                    g.instances_now,
                    g.bytes_now,
                    g.delta_bytes
                )?;
            }
        }
        OutputFormat::Text => {
            println!(
                "Hotspots (by bytes) — total {} across {} instances",
                format_bytes(report.total_bytes),
                report.total_instances
            );
            let mut top = Table::new();
            top.load_preset(UTF8_FULL);
            top.set_header(vec!["Rank", "Bytes", "% heap", "Instances", "Class"]);
            for h in &report.top_by_bytes {
                top.add_row(vec![
                    h.rank_by_bytes.to_string(),
                    format_bytes(h.bytes),
                    format!("{:.1}%", h.pct_of_heap),
                    h.instances.to_string(),
                    h.class_name.clone(),
                ]);
            }
            println!("{top}");

            if !report.growers.is_empty() {
                println!("\nFastest growers since last sample");
                let mut grow = Table::new();
                grow.load_preset(UTF8_FULL);
                grow.set_header(vec!["Δ bytes", "Δ inst", "Now (bytes)", "Class"]);
                for g in &report.growers {
                    grow.add_row(vec![
                        format_signed_bytes(g.delta_bytes),
                        format_signed(g.delta_instances),
                        format_bytes(g.bytes_now),
                        g.class_name.clone(),
                    ]);
                }
                println!("{grow}");
            }
        }
    }
    Ok(())
}

pub fn emit_heap_analysis(analysis: &HeapAnalysis, format: OutputFormat) -> Result<()> {
    match format {
        OutputFormat::Json => writeln!(io::stdout(), "{}", serde_json::to_string_pretty(analysis)?)?,
        OutputFormat::Csv => {
            writeln!(io::stdout(), "class_name,instances,shallow_bytes")?;
            for r in &analysis.classes {
                writeln!(
                    io::stdout(),
                    "\"{}\",{},{}",
                    csv_escape(&r.class_name),
                    r.instances,
                    r.shallow_bytes
                )?;
            }
        }
        OutputFormat::Text => {
            println!(
                "Hprof {} | objects={} | shallow={}",
                analysis.path,
                analysis.total_instances,
                format_bytes(analysis.total_shallow_bytes)
            );
            let mut table = Table::new();
            table.load_preset(UTF8_FULL);
            table.set_header(vec!["Shallow", "Instances", "Class"]);
            for r in &analysis.classes {
                table.add_row(vec![
                    format_bytes(r.shallow_bytes),
                    r.instances.to_string(),
                    r.class_name.clone(),
                ]);
            }
            println!("{table}");
        }
    }
    Ok(())
}

fn format_bytes(n: u64) -> String {
    const KIB: u64 = 1024;
    if n >= KIB * KIB {
        format!("{:.2} MiB", n as f64 / (KIB * KIB) as f64)
    } else if n >= KIB {
        format!("{:.2} KiB", n as f64 / KIB as f64)
    } else {
        format!("{n} B")
    }
}

fn format_signed_bytes(n: i64) -> String {
    if n >= 0 {
        format!("+{}", format_bytes(n as u64))
    } else {
        format!("-{}", format_bytes((-n) as u64))
    }
}

fn format_signed(n: i64) -> String {
    if n >= 0 {
        format!("+{n}")
    } else {
        n.to_string()
    }
}

fn csv_escape(s: &str) -> String {
    s.replace('"', "\"\"")
}