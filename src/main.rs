mod agent;
mod heap;
mod histogram;
mod hotspots;
mod jvm;
mod report;
mod web;

use std::path::PathBuf;
use std::time::Duration;

use anyhow::Result;
use clap::{Parser, Subcommand};

use crate::report::OutputFormat;

#[derive(Parser)]
#[command(name = "jmd", version, about = "JVM memory agent: jcmd attach, hotspots, hprof analysis")]
struct Cli {
    /// Path to jcmd (default: $JAVA_HOME/bin/jcmd or jcmd on PATH)
    #[arg(long, global = true)]
    jcmd: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// List local Java processes (jcmd -l)
    List {
        #[arg(long, default_value = "text")]
        format: OutputFormat,
    },
    /// GC.heap_info for a PID
    HeapInfo {
        pid: u32,
        #[arg(long, default_value = "text")]
        format: OutputFormat,
    },
    /// GC.class_histogram (parsed)
    Histogram {
        pid: u32,
        #[arg(long, default_value = "text")]
        format: OutputFormat,
    },
    /// Single-sample memory hotspots from class histogram
    Hotspots {
        pid: u32,
        #[arg(long, default_value_t = 25)]
        top: usize,
        #[arg(long, default_value = "text")]
        format: OutputFormat,
    },
    /// Agent: poll histogram and report top classes + growth vs previous sample
    Agent {
        pid: u32,
        #[arg(long, default_value = "5s", value_parser = parse_duration)]
        interval: Duration,
        #[arg(long, default_value_t = 25)]
        top: usize,
        /// Stop after N samples (default: run until Ctrl+C)
        #[arg(long)]
        samples: Option<u32>,
        #[arg(long, default_value = "text")]
        format: OutputFormat,
    },
    /// Write a heap dump (GC.heap_dump)
    Dump {
        pid: u32,
        #[arg(short, long)]
        output: PathBuf,
        /// Pass -all to include unreachable objects (avoids full GC for inspection)
        #[arg(long)]
        all: bool,
    },
    /// Analyze an on-disk .hprof file (instance counts & shallow sizes)
    Analyze {
        path: PathBuf,
        #[arg(long, default_value_t = 25)]
        top: usize,
        #[arg(long, default_value = "text")]
        format: OutputFormat,
    },
    /// Web dashboard: live memory hotspot charts (SSE)
    Serve {
        pid: u32,
        #[arg(long, default_value_t = 3030)]
        port: u16,
        #[arg(long, default_value = "5s", value_parser = parse_duration)]
        interval: Duration,
        #[arg(long, default_value_t = 20)]
        top: usize,
    },
}

fn parse_duration(s: &str) -> Result<Duration, String> {
    let s = s.trim();
    if let Some(num) = s.strip_suffix('s') {
        num.parse::<u64>()
            .map(Duration::from_secs)
            .map_err(|e| e.to_string())
    } else if let Some(num) = s.strip_suffix("ms") {
        num.parse::<u64>()
            .map(Duration::from_millis)
            .map_err(|e| e.to_string())
    } else {
        s.parse::<u64>()
            .map(Duration::from_secs)
            .map_err(|_| "use duration like 5s or 500ms".to_string())
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let jcmd = jvm::resolve_jcmd(cli.jcmd.as_deref())?;

    match cli.command {
        Commands::List { format } => {
            let procs = jvm::list_processes(&jcmd)?;
            report::emit_process_list(&procs, format)?;
        }
        Commands::HeapInfo { pid, format } => {
            let raw = jvm::heap_info(&jcmd, pid)?;
            report::emit_heap_info(&raw, format)?;
        }
        Commands::Histogram { pid, format } => {
            let snap = jvm::class_histogram(&jcmd, pid, false)?;
            report::emit_histogram(&snap, format)?;
        }
        Commands::Hotspots { pid, top, format } => {
            let snap = jvm::class_histogram(&jcmd, pid, false)?;
            let hs = hotspots::from_snapshot(&snap, top);
            report::emit_hotspots(&hs, format)?;
        }
        Commands::Agent {
            pid,
            interval,
            top,
            samples,
            format,
        } => {
            agent::run(&jcmd, pid, interval, top, samples, format)?;
        }
        Commands::Dump { pid, output, all } => {
            jvm::heap_dump(&jcmd, pid, &output, all)?;
            eprintln!("heap dump written to {}", output.display());
        }
        Commands::Analyze { path, top, format } => {
            let analysis = heap::analyze_hprof(&path, top)?;
            report::emit_heap_analysis(&analysis, format)?;
        }
        Commands::Serve {
            pid,
            port,
            interval,
            top,
        } => {
            web::run(jcmd, pid, port, interval, top).await?;
        }
    }

    Ok(())
}