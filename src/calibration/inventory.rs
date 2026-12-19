//! Source-level audit of gameplay rules. File and consumer names bind a
//! review to its implementation independently of formatting and line order.
//! This is a lexical report, not a claim that every literal is measurable.
use anyhow::{Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
};

#[cfg(test)]
#[path = "../../tests/unit/calibration/inventory.rs"]
mod tests;

const CATALOG: &str = include_str!("rule_catalog.tsv");

#[derive(Clone, Copy)]
struct Review<'a> {
    class: &'a str,
    units: &'a str,
    basis: &'a str,
    constraint: &'a str,
    regression: &'a str,
}
type Catalog<'a> = BTreeMap<(&'a str, &'a str), Review<'a>>;

fn catalog(text: &str) -> Result<Catalog<'_>> {
    let mut rules = BTreeMap::new();
    for (i, line) in text.lines().enumerate().skip(1) {
        let fields = line.split('\t').collect::<Vec<_>>();
        let &[file, names, class, units, basis, constraint, regression] = fields.as_slice() else {
            anyhow::bail!("rule_catalog.tsv line {} must contain seven fields", i + 1);
        };
        ensure!(
            fields.iter().all(|s| !s.trim().is_empty())
                && matches!(
                    class,
                    "safety" | "engineering" | "layout" | "fitted" | "fallback" | "preference"
                ),
            "incomplete review or unknown class on rule_catalog.tsv line {}",
            i + 1
        );
        let review = Review {
            class,
            units,
            basis,
            constraint,
            regression,
        };
        for name in names.split_whitespace() {
            ensure!(
                rules.insert((file, name), review).is_none(),
                "duplicate rule review for {file}::{name}"
            );
        }
    }
    ensure!(!rules.is_empty(), "empty numeric rule catalog");
    Ok(rules)
}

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

// Recognize named functions and constants in these Rust and CUDA sources.
// Unlike a search for '(' this does not attribute a kernel's guards to
// a for-loop, intrinsic, or local call. A nested table keeps its own name.
fn declaration(s: &str, kernel: bool) -> Option<&str> {
    if kernel {
        if s.starts_with("constexpr ") || s.contains("__constant__") {
            return s.split(['=', '[']).next()?.split_whitespace().next_back();
        }
        return (s.starts_with("__device__")
            || s.contains("__global__")
            || s.starts_with("RUSH_HD "))
        .then(|| s.split_once('(')?.0.split_whitespace().next_back())
        .flatten();
    }
    let s = if let Some(s) = s.strip_prefix("pub(") {
        s.split_once(')')?.1.trim_start()
    } else {
        s.strip_prefix("pub ").unwrap_or(s)
    };
    let s = s.strip_prefix("unsafe ").unwrap_or(s);
    let name = s
        .strip_prefix("fn ")
        .or_else(|| s.strip_prefix("const fn "))
        .or_else(|| s.strip_prefix("const "))
        .or_else(|| s.strip_prefix("static "))?;
    name.split(['(', ':', '<', ' ']).next()
}

fn relevant(s: &str) -> bool {
    s.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .any(|token| token.as_bytes().first().is_some_and(u8::is_ascii_digit))
        || [
            "if ",
            "match ",
            "matches!",
            "=>",
            "&&",
            "||",
            "return ",
            "ensure!",
            "contains(",
            "is_some_and(",
            "is_none_or(",
        ]
        .iter()
        .any(|v| s.contains(v))
}

#[derive(Default)]
struct Audit {
    // A partial inventory is useful while developing new rules. Keep the
    // missing reviews visible in the report and fail the repository test.
    unreviewed: BTreeSet<String>,
}

impl Audit {
    fn scan(
        &mut self,
        file: &str,
        text: &str,
        rules: &Catalog<'_>,
        out: &mut impl Write,
    ) -> Result<()> {
        let kernel = file.starts_with("kernels/");
        let mut stack = Vec::new();
        let mut depth = 0i32;
        if !rules.contains_key(&(file, "module")) {
            self.unreviewed.insert(format!("{file}::module"));
        }
        for (i, line) in text.lines().enumerate() {
            let s = line.split("//").next().unwrap_or_default().trim();
            if s.is_empty() || s.starts_with("#[") {
                continue;
            }
            let name = declaration(s, kernel);
            if let Some(owner) = name {
                stack.push((owner, depth));
            }
            let owner = stack.last().map_or("module", |&(name, _)| name);
            if name.is_some() || relevant(s) {
                let review = rules.get(&(file, owner)).copied().unwrap_or_else(|| {
                    self.unreviewed.insert(format!("{file}::{owner}"));
                    Review {
                        class: "unreviewed",
                        units: "unknown",
                        basis: "unknown",
                        constraint: "add consumer to rule_catalog.tsv",
                        regression: "missing",
                    }
                });
                writeln!(
                    out,
                    "{file}\t{}\t{owner}\t{}\t{}\t{}\t{}\t{}\t{}",
                    i + 1,
                    review.class,
                    review.units,
                    review.constraint,
                    review.regression,
                    s.replace('\t', " "),
                    review.basis
                )?;
            }
            depth += s.matches('{').count() as i32 - s.matches('}').count() as i32;
            if stack.last().is_some_and(|&(_, start)| depth == start)
                && (s.ends_with(';') || s.ends_with('}'))
            {
                stack.pop();
            }
        }
        Ok(())
    }

    fn report(out: &mut impl Write) -> Result<Self> {
        let mut paths = vec![];
        for root in ["src/control", "src/physics", "kernels"] {
            sources(Path::new(root), &mut paths)?;
        }
        let rules = catalog(CATALOG)?;
        let mut audit = Self::default();
        paths.sort();
        writeln!(
            out,
            "source\tline\tconsumer\tclass\tunit_family\tcalibration_or_constraint\tregression\texpression\tevidence"
        )?;
        for path in paths {
            let file = path.to_string_lossy().replace('\\', "/");
            audit.scan(&file, &fs::read_to_string(path)?, &rules, out)?;
        }
        Ok(audit)
    }
}

pub(super) fn write(dir: &Path) -> Result<()> {
    let mut out = BufWriter::new(crate::recording::create_output(&dir.join("inventory.tsv"))?);
    let audit = Audit::report(&mut out)?;
    out.flush()?;
    for name in audit.unreviewed {
        eprintln!("Missing review for {name} in src/calibration/rule_catalog.tsv");
    }
    Ok(())
}
