//! A reproducible source inventory for review. Include implementation
//! constants too so a new gate does not disappear from the audit merely
//! because its unit cannot be inferred from the expression.
use anyhow::Result;
use std::{
    fs,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};

fn sources(path: &Path, paths: &mut Vec<PathBuf>) -> Result<()> {
    for file in fs::read_dir(path)? {
        let path = file?.path();
        if path.is_dir() {
            sources(&path, paths)?;
        } else if matches!(
            path.extension().and_then(|p| p.to_str()),
            Some("rs" | "cu" | "cuh" | "h")
        ) {
            paths.push(path);
        }
    }
    Ok(())
}
fn category(file: &str, s: &str) -> (&'static str, &'static str, &'static str, &'static str) {
    if [
        "STALE_US",
        "MAX_SWING_HOLD",
        "COOLDOWN",
        "jump_tap",
        "self.ready(",
        ".focused",
        "overflow",
    ]
    .iter()
    .any(|v| s.contains(v))
    {
        (
            "safety",
            "clock or state",
            "keep fixed",
            "focus, stale and hold tests",
        )
    } else if [
        "HORIZON",
        "WIDTH:",
        "capacity",
        "len()",
        "enumerate()",
        "blockIdx",
        "threadIdx",
        "warp",
        "MAX_BLOCKS",
    ]
    .iter()
    .any(|v| s.contains(v))
    {
        (
            "engineering",
            "work or capacity",
            "benchmark",
            "latency and overflow",
        )
    } else if file.starts_with("kernels/") {
        if file.ends_with(".h") || s.contains("width") || s.contains("height") {
            (
                "layout",
                "reference pixels or ABI",
                "reference layout",
                "synthetic CUDA layout",
            )
        } else {
            (
                "detector",
                "pixel or color channel",
                "review against independent image labels",
                "labeled gameplay frames",
            )
        }
    } else if s.contains("ROOT_X") || s.contains("REFERENCE") || s.contains("TICK:") {
        (
            "specification",
            "reference pixels or seconds",
            "shared geometry or unit conversion",
            "reference sizes",
        )
    } else if s.contains("risk")
        || s.contains("utility")
        || s.contains("reward")
        || s.contains("MISSED_WINDOW")
    {
        (
            "preference",
            "route utility",
            "grouped score and damage validation",
            "planner utility",
        )
    } else if file.contains("world.rs") || s.contains("hp") {
        (
            "health and value",
            "HP or score",
            "observed effects and score consensus",
            "low HP and shield",
        )
    } else if file.contains("projectile") || file.contains("grapple") || s.contains("hook") {
        (
            "attachment",
            "position, time or contact",
            "relative motion and launch profile",
            "live-33:1:8493 and 3:10849",
        )
    } else if file.contains("healing")
        || file.contains("attachment")
        || s.contains("cross")
        || s.contains("marker")
    {
        (
            "visibility",
            "pixels or elapsed age",
            "overlap and conditional residuals",
            "live-33:2:1097,1607,8876",
        )
    } else if file.contains("cadence")
        || s.contains("time")
        || s.contains(".t ")
        || s.contains("held")
        || s.contains("delay")
    {
        (
            "timing",
            "seconds, ticks or counts",
            "conditional cadence and response profile",
            "live-31:4:6444 and live-33:2:1097",
        )
    } else if file.contains("physics")
        || file.contains("route")
        || file.contains("window")
        || file.contains("planner")
    {
        (
            "kinematics",
            "pixels, px/s or seconds",
            "flight fits and grouped prediction intervals",
            "reviewed landings and live-33:2:9503",
        )
    } else {
        (
            "control",
            "branch, index or filter coefficient",
            "audit individually before promotion",
            "all 47 controllers",
        )
    }
}

pub(super) fn write(dir: &Path) -> Result<()> {
    let mut paths = vec![];
    for root in ["src/control", "src/physics", "kernels"] {
        sources(Path::new(root), &mut paths)?;
    }
    paths.sort();
    let mut out = BufWriter::new(crate::recording::create_output(&dir.join("inventory.tsv"))?);
    writeln!(
        out,
        "source\tline\tconsumer\tclass\tunit_family\tcalibration_or_constraint\tregression\texpression"
    )?;
    for path in paths {
        let file = path.to_string_lossy().replace('\\', "/");
        let text = fs::read_to_string(&path)?;
        let mut owner = "module";
        for (i, line) in text.lines().enumerate() {
            let s = line.split("//").next().unwrap_or_default().trim();
            if s.is_empty() || s.starts_with("#[") {
                continue;
            }
            if let Some(name) = s
                .split_once("fn ")
                .map(|t| t.1)
                .or_else(|| s.split_once("const ").map(|t| t.1))
            {
                owner = name.split(['(', ':', '<', ' ']).next().unwrap_or_default();
            } else if file.starts_with("kernels/")
                && s.contains('(')
                && s.contains('{')
                && !s.starts_with("if")
            {
                owner = s
                    .split('(')
                    .next()
                    .unwrap()
                    .split_whitespace()
                    .last()
                    .unwrap_or("kernel");
            }
            if !s.bytes().any(|b| b.is_ascii_digit())
                && ![
                    "if ",
                    "match ",
                    "=>",
                    "&&",
                    "||",
                    "return ",
                    "ensure!",
                    "contains(",
                ]
                .iter()
                .any(|v| s.contains(v))
            {
                continue;
            }
            let (class, units, fit, case) = category(&file, s);
            writeln!(
                out,
                "{file}\t{}\t{owner}\t{class}\t{units}\t{fit}\t{case}\t{}",
                i + 1,
                s.replace('\t', " ")
            )?;
        }
    }
    out.flush()?;
    Ok(())
}
