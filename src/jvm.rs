use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, Context, Result};

use crate::histogram::{ClassHistogram, parse_class_histogram};

#[derive(Debug, Clone, serde::Serialize)]
pub struct JavaProcess {
    pub pid: u32,
    pub main_class: String,
    pub cmdline: String,
}

pub fn resolve_jcmd(explicit: Option<&Path>) -> Result<PathBuf> {
    if let Some(p) = explicit {
        if p.is_file() {
            return Ok(p.to_path_buf());
        }
        bail!("jcmd not found at {}", p.display());
    }

    if let Ok(home) = std::env::var("JAVA_HOME") {
        let candidate = PathBuf::from(home).join("bin").join("jcmd");
        if candidate.is_file() {
            return Ok(candidate);
        }
    }

    which_jcmd().context(
        "could not find `jcmd`; set JAVA_HOME or pass --jcmd /path/to/jcmd",
    )
}

fn which_jcmd() -> Result<PathBuf> {
    let out = Command::new("which").arg("jcmd").output();
    match out {
        Ok(o) if o.status.success() => {
            let path = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if path.is_empty() {
                bail!("which jcmd returned empty path");
            }
            Ok(PathBuf::from(path))
        }
        _ => bail!("jcmd not on PATH"),
    }
}

/// Parse `jcmd -l` output lines like:
/// `12345 com.example.Main "arg1 arg2"`
pub fn list_processes(jcmd: &Path) -> Result<Vec<JavaProcess>> {
    let output = Command::new(jcmd)
        .arg("-l")
        .output()
        .with_context(|| format!("failed to run {}", jcmd.display()))?;

    if !output.status.success() {
        bail!(
            "jcmd -l failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let text = String::from_utf8_lossy(&output.stdout);
    let mut processes = Vec::new();

    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(proc) = parse_jcmd_list_line(line) {
            processes.push(proc);
        }
    }

    Ok(processes)
}

fn parse_jcmd_list_line(line: &str) -> Option<JavaProcess> {
    let mut parts = line.splitn(3, ' ');
    let pid: u32 = parts.next()?.parse().ok()?;
    let main = parts.next()?.to_string();
    let rest = parts.next().unwrap_or("").trim().trim_matches('"').to_string();
    Some(JavaProcess {
        pid,
        main_class: main.clone(),
        cmdline: if rest.is_empty() { main } else { rest },
    })
}

pub fn heap_info(jcmd: &Path, pid: u32) -> Result<String> {
    run_jcmd(jcmd, pid, &["GC.heap_info"])
}

pub fn class_histogram(jcmd: &Path, pid: u32, all: bool) -> Result<ClassHistogram> {
    let mut args = vec!["GC.class_histogram"];
    let all_flag;
    if all {
        all_flag = "-all";
        args.push(all_flag);
    }
    let raw = run_jcmd(jcmd, pid, &args)?;
    parse_class_histogram(pid, &raw)
}

pub fn heap_dump(jcmd: &Path, pid: u32, output: &Path, all: bool) -> Result<()> {
    let mut cmd = Command::new(jcmd);
    cmd.arg(pid.to_string()).arg("GC.heap_dump");
    if all {
        cmd.arg("-all");
    }
    cmd.arg(output);
    let status = cmd
        .status()
        .with_context(|| format!("failed to run {}", jcmd.display()))?;
    if !status.success() {
        bail!("GC.heap_dump failed with status {}", status);
    }
    Ok(())
}

fn run_jcmd(jcmd: &Path, pid: u32, command_parts: &[&str]) -> Result<String> {
    let mut cmd = Command::new(jcmd);
    cmd.arg(pid.to_string());
    for p in command_parts {
        cmd.arg(p);
    }
    let output = cmd
        .output()
        .with_context(|| format!("failed to run {}", jcmd.display()))?;

    if !output.status.success() {
        bail!(
            "jcmd {:?} failed: {}",
            command_parts.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}
