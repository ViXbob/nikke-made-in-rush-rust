//! Source-level audit of gameplay rules. Hash each consumer's ordered
//! expression tokens, including multiline continuations and CLI attributes.
//! This is a lexical change detector. Evidence and units still need review.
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
const REVIEWED: &str = include_str!("expression_review.tsv");
const HASH_HEADER: &str = "source\tconsumer\tblake3";

#[derive(Clone, Copy)]
struct Review<'a> {
    class: &'a str,
    units: &'a str,
    basis: &'a str,
    constraint: &'a str,
    regression: &'a str,
    support: &'a str,
    failure: &'a str,
}
type Catalog<'a> = BTreeMap<(&'a str, &'a str), Review<'a>>;

fn catalog(text: &str) -> Result<Catalog<'_>> {
    let mut rules = BTreeMap::new();
    for (i, line) in text.lines().enumerate().skip(1) {
        let fields = line.split('\t').collect::<Vec<_>>();
        let &[
            file,
            names,
            class,
            units,
            basis,
            constraint,
            regression,
            support,
            failure,
        ] = fields.as_slice()
        else {
            anyhow::bail!("rule_catalog.tsv line {} must contain nine fields", i + 1);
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
            support,
            failure,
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
    let s = s.strip_prefix("extern \"system\" ").unwrap_or(s);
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

// Normalize tokens across lines. Comments, spacing and line endings
// may change without a review. Keep string values (including whitespace)
// and word boundaries. A changed name, operator or table value is material.
#[derive(Default)]
struct Lexer {
    block: u32,
}

impl Lexer {
    fn line(&mut self, raw: &str) -> (String, Vec<u8>, i32) {
        let mut display = String::new();
        let mut tokens = Vec::new();
        let mut braces = 0;
        let mut chars = raw.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '/' && chars.peek() == Some(&'*') {
                chars.next();
                self.block += 1;
                display.push(' ');
                continue;
            }
            if self.block > 0 {
                if c == '*' && chars.peek() == Some(&'/') {
                    chars.next();
                    self.block -= 1;
                }
                continue;
            }
            if c == '/' && chars.peek() == Some(&'/') {
                break;
            }
            let start = display.len();
            display.push(c);
            if c.is_whitespace() {
                continue;
            }
            if c == '"' {
                while let Some(ch) = chars.next() {
                    display.push(ch);
                    if ch == '"' {
                        break;
                    }
                    if ch == '\\'
                        && let Some(next) = chars.next()
                    {
                        display.push(next);
                    }
                }
            } else if c == '\'' && chars.clone().nth(1) == Some('\'') {
                // Match single characters while preserving Rust lifetimes.
                display.extend(chars.by_ref().take(2));
            } else if c == '_' || c.is_alphanumeric() {
                while let Some(ch) = chars.next_if(|ch| ch.is_alphanumeric() || *ch == '_') {
                    display.push(ch);
                }
            } else {
                braces += i32::from(c == '{') - i32::from(c == '}');
            }
            tokens.extend(&display.as_bytes()[start..]);
            tokens.push(0);
        }
        (display, tokens, braces)
    }
}

type Digests = BTreeMap<String, blake3::Hash>;

fn reviewed(text: &str) -> Result<Digests> {
    let mut lines = text.lines();
    ensure!(
        lines.next() == Some(HASH_HEADER),
        "invalid expression review header"
    );
    let mut result = BTreeMap::new();
    for line in lines {
        let fields: Vec<_> = line.split('\t').collect();
        let &[file, name, hex] = fields.as_slice() else {
            anyhow::bail!("malformed expression review");
        };
        let id = format!("{file}::{name}");
        ensure!(
            !file.is_empty()
                && !name.is_empty()
                && result
                    .insert(id.clone(), blake3::Hash::from_hex(hex)?)
                    .is_none(),
            "empty or duplicate expression review for {id}"
        );
    }
    Ok(result)
}

#[derive(Default)]
struct Audit {
    unreviewed: BTreeSet<String>,
    changes: BTreeSet<String>,
    expected: Digests,
    actual: Digests,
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
        let mut lexer = Lexer::default();
        let mut rows = Vec::new();
        let mut hashes = BTreeMap::<String, blake3::Hasher>::new();
        hashes.insert("module".into(), blake3::Hasher::new());
        for (i, line) in text.lines().enumerate() {
            let (display, tokens, braces) = lexer.line(line);
            let s = display.trim();
            if s.is_empty() {
                continue;
            }
            let name = declaration(s, kernel);
            if let Some(owner) = name {
                stack.push((owner.to_owned(), depth));
            }
            let owner = stack.last().map_or("module", |(name, _)| name.as_str());
            // Hash the entire body including lines without numeric literals.
            // This includes a changed operand on an otherwise bare line.
            hashes.entry(owner.to_owned()).or_default().update(&tokens);
            if name.is_some() || relevant(s) {
                rows.push((i + 1, owner.to_owned(), s.replace('\t', " ")));
            }
            depth += braces;
            if stack.last().is_some_and(|&(_, start)| depth == start)
                && (s.ends_with(';') || s.ends_with('}'))
            {
                stack.pop();
            }
        }
        ensure!(
            lexer.block == 0 && depth == 0 && stack.is_empty(),
            "unbalanced source in {file}"
        );
        for (owner, hasher) in hashes {
            let id = format!("{file}::{owner}");
            if !rules.contains_key(&(file, &owner)) {
                self.unreviewed.insert(id.clone());
            }
            let digest = hasher.finalize();
            if self.expected.get(&id) != Some(&digest) {
                self.changes.insert(id.clone());
            }
            self.actual.insert(id, digest);
        }
        for (line, owner, s) in rows {
            let id = format!("{file}::{owner}");
            let r = rules.get(&(file, &owner)).copied().unwrap_or(Review {
                class: "unreviewed",
                units: "unknown",
                basis: "unknown",
                constraint: "add consumer to rule_catalog.tsv",
                regression: "missing",
                support: "unknown",
                failure: "unknown",
            });
            let status = if self.unreviewed.contains(&id) {
                "unreviewed"
            } else if self.changes.contains(&id) {
                "changed"
            } else {
                "reviewed"
            };
            writeln!(
                out,
                "{file}\t{line}\t{owner}\t{}\t{}\t{}\t{}\t{s}\t{}\t{}\t{}\t{}\t{status}",
                r.class,
                r.units,
                r.constraint,
                r.regression,
                r.basis,
                r.support,
                r.failure,
                self.actual[&id]
            )?;
        }
        Ok(())
    }

    fn report(out: &mut impl Write) -> Result<Self> {
        let mut paths = vec![];
        for root in [
            "src/control",
            "src/physics",
            "kernels",
            "src/model",
            "src/session/play",
        ] {
            sources(Path::new(root), &mut paths)?;
        }
        paths.extend(
            [
                "src/session/mod.rs",
                "src/session/live.rs",
                "src/session/play.rs",
                "src/session/batch.rs",
                "src/session/replay/decisions.rs",
                "src/rush_pose.rs",
            ]
            .map(PathBuf::from),
        );
        let rules = catalog(CATALOG)?;
        let mut audit = Self {
            expected: reviewed(REVIEWED)?,
            ..Self::default()
        };
        paths.sort();
        writeln!(
            out,
            "source\tline\tconsumer\tclass\tunit_family\tcalibration_or_constraint\tregression\texpression\tevidence\tsupport\tfailure_mode\tconsumer_blake3\treview_status"
        )?;
        for path in paths {
            let file = path.to_string_lossy().replace('\\', "/");
            audit.scan(&file, &fs::read_to_string(path)?, &rules, out)?;
        }
        for id in audit.expected.keys() {
            if !audit.actual.contains_key(id) {
                audit.changes.insert(id.clone());
            }
        }
        Ok(audit)
    }

    fn manifest(&self) -> String {
        let mut text = format!("{HASH_HEADER}\n");
        for (id, hash) in &self.actual {
            let (file, name) = id.split_once("::").unwrap();
            text.push_str(&format!("{file}\t{name}\t{hash}\n"));
        }
        text
    }
}

pub(super) fn write(dir: &Path) -> Result<()> {
    let mut out = BufWriter::new(crate::recording::create_output(&dir.join("inventory.tsv"))?);
    let audit = Audit::report(&mut out)?;
    out.flush()?;
    let mut hashes = crate::recording::create_output(&dir.join("inventory-hashes.tsv"))?;
    hashes.write_all(audit.manifest().as_bytes())?;
    for name in audit.unreviewed {
        eprintln!("Missing review for {name} in src/calibration/rule_catalog.tsv");
    }
    for name in audit.changes {
        eprintln!("Review changed consumer {name} against src/calibration/expression_review.tsv");
    }
    Ok(())
}
