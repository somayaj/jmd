# jmd — JVM memory agent & heap profiler

`jmd` attaches to local JVM processes through the JDK **`jcmd`** tool (same user/host as the target JVM). It can run as a lightweight **profiling agent** that samples class histograms, surfaces **memory hotspots** (top classes and fastest growers), capture heap dumps, and analyze `.hprof` files.

## Requirements

- Rust 1.70+
- A JDK on `PATH` or `JAVA_HOME` (for `jcmd`)

## Quick start

```bash
cargo build --release

# List attachable Java processes
./target/release/jmd list

# One-shot class histogram + hotspots
./target/release/jmd hotspots 12345

# Agent mode: poll every 5s, show top growers
./target/release/jmd agent 12345 --interval 5s --top 20

# Web dashboard (live hotspot bars + growers)
./target/release/jmd serve 12345 --port 3030 --interval 5s --top 20
# Open http://127.0.0.1:3030/

# Heap dump + shallow instance summary from dump
./target/release/jmd dump 12345 -o /tmp/heap.hprof
./target/release/jmd analyze /tmp/heap.hprof --top 30
```

## Commands

| Command | Description |
|---------|-------------|
| `list` | List JVMs (`jcmd -l`) |
| `heap-info <pid>` | `GC.heap_info` |
| `histogram <pid>` | `GC.class_histogram` (parsed table) |
| `hotspots <pid>` | Histogram + ranked hotspots |
| `agent <pid>` | Repeated samples; highlights growth between ticks |
| `serve <pid>` | HTTP dashboard + SSE live hotspot updates |
| `dump <pid> -o path` | `GC.heap_dump` |
| `analyze <file.hprof>` | Parse hprof; class instance counts & shallow bytes |

## Output formats

Most report commands accept `--format text|json|csv`.

## Notes

- `GC.class_histogram` triggers a heap inspection and often a **Full GC** unless you pass histogram options via future flags.
- Deep **retained-size** analysis (dominator tree) is not included in v0.1; use [heap-rs](https://crates.io/crates/heap-rs) on dumps for MAT-like retained sizes.
- Remote JVMs are out of scope; use JMX/RMI or run `jmd` on the same machine as the process.