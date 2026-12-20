use super::*;

#[test]
fn all_policy_and_detector_consumers_have_reviewed_sources() -> Result<()> {
    let mut out = Vec::new();
    let audit = Audit::report(&mut out)?;
    assert!(
        audit.unreviewed.is_empty(),
        "review these consumers in src/calibration/rule_catalog.tsv: {:?}",
        audit.unreviewed
    );
    let report = String::from_utf8(out)?;
    for row in report.lines().skip(1) {
        let fields = row.split('\t').collect::<Vec<_>>();
        assert_eq!(fields.len(), 13, "{row}");
        assert!(fields[9..11].iter().all(|s| !s.trim().is_empty()));
        blake3::Hash::from_hex(fields[11])?;
    }
    for ((file, name), rule) in catalog(CATALOG)? {
        assert!(Path::new(file).is_file(), "unknown source {file}");
        assert!(
            audit.actual.contains_key(&format!("{file}::{name}")),
            "obsolete review {file}::{name}"
        );
        assert!(
            Path::new(rule.basis).is_file(),
            "missing evidence {}",
            rule.basis
        );
        assert!(
            rule.regression.starts_with("tests/") && Path::new(rule.regression).is_file(),
            "missing test {}",
            rule.regression
        );
    }
    Ok(())
}

#[test]
fn expression_review_matches_current_consumers() -> Result<()> {
    let audit = Audit::report(&mut std::io::sink())?;
    assert!(
        audit.changes.is_empty(),
        "Changed, missing or obsolete consumers in src/calibration/expression_review.tsv. Review the diff before accepting a new manifest: {:?}",
        audit.changes
    );
    for file in [
        "src/model/batch.rs::advance",
        "src/model/mod.rs::validate",
        "src/session/play.rs::repeat",
        "src/session/play/keyboard.rs::poll",
        "src/session/play/restart.rs::advance",
        "src/session/play/ending.rs::depleted",
        "src/session/replay/decisions.rs::read_focus",
    ] {
        assert!(
            audit.expected.contains_key(file),
            "skipped safety or model rule {file}"
        );
    }
    Ok(())
}

#[test]
#[ignore = "write a candidate to target for review without updating the approved hashes"]
fn export_review_candidate() -> Result<()> {
    let audit = Audit::report(&mut std::io::sink())?;
    assert!(
        audit.unreviewed.is_empty(),
        "missing catalog entries: {:?}",
        audit.unreviewed
    );
    fs::create_dir_all("target")?;
    fs::write("target/inventory-hashes.tsv", audit.manifest())?;
    Ok(())
}

#[test]
fn changed_values_gates_and_continuations_in_a_known_consumer_require_review() -> Result<()> {
    let scan = |source: &str| -> Result<Digests> {
        let mut audit = Audit::default();
        audit.scan(
            "src/control/flight.rs",
            source,
            &catalog(CATALOG)?,
            &mut std::io::sink(),
        )?;
        Ok(audit.actual)
    };
    let source = r#"fn ready(t: f64) -> bool {
        let marker = "} // not a comment";
        t > 0.060 &&
            grounded
    }"#;
    let base = scan(source)?;
    let formatted = "/* { */\r\n".to_owned()
        + &source.replace(
            "t > 0.060 &&\n            grounded",
            "t> 0.060 /* guard */&& grounded // }",
        );
    assert_eq!(base, scan(&formatted)?);
    for (before, after) in [
        ("0.060", "0.061"),
        (" > ", " >= "),
        ("grounded", "airborne"),
        ("&&", "||"),
        ("a comment", "another value"),
    ] {
        let revised = scan(&source.replace(before, after))?;
        assert_eq!(
            base["src/control/flight.rs::module"],
            revised["src/control/flight.rs::module"]
        );
        assert_ne!(
            base["src/control/flight.rs::ready"],
            revised["src/control/flight.rs::ready"]
        );
    }
    Ok(())
}

#[test]
fn module_attributes_and_nested_tables_have_reviewed_identities() -> Result<()> {
    let scan = |source: &str| -> Result<Digests> {
        let mut audit = Audit::default();
        audit.scan(
            "src/session/play.rs",
            source,
            &catalog(CATALOG)?,
            &mut std::io::sink(),
        )?;
        Ok(audit.actual)
    };
    let source =
        "#[arg(default_value_t=10)]\nfn repeat() {\n const LIMIT:[u8;2]=[1,2];\n check(LIMIT);\n}";
    let base = scan(source)?;
    for (owner, from, to) in [
        ("module", "10", "11"),
        ("LIMIT", "1,2", "1,3"),
        ("repeat", "check", "skip"),
    ] {
        let updated = scan(&source.replace(from, to))?;
        assert_ne!(
            base[&format!("src/session/play.rs::{owner}")],
            updated[&format!("src/session/play.rs::{owner}")]
        );
    }
    Ok(())
}

#[test]
fn invalid_or_duplicate_expression_reviews_fail_closed() {
    let hash = blake3::hash(b"example");
    let row = format!("src/example.rs\texample\t{hash}");
    assert!(reviewed(&format!("{HASH_HEADER}\n{row}\n{row}")).is_err());
    assert!(reviewed(&format!("{HASH_HEADER}\nx\ty\tbad")).is_err());
    assert!(reviewed(&format!("{HASH_HEADER}\nx\t{hash}")).is_err());
}

#[test]
fn review_tracks_declarations_and_categorical_gates_without_line_pins() -> Result<()> {
    let rules = catalog(CATALOG)?;
    let mut audit = Audit::default();
    let mut report = Vec::new();
    audit.scan(
        "src/control/flight.rs",
        "
        fn ready(&self, now: f64) -> bool {
            if self.attempted {
                return false;
            }
            now > self.start
        }
        pub(in crate::control) fn added_guard() -> bool { true }
        const NEW_THRESHOLD: f64 = 9.5;
    ",
        &rules,
        &mut report,
    )?;
    assert_eq!(audit.unreviewed.len(), 2);
    for name in ["added_guard", "NEW_THRESHOLD"] {
        assert!(
            audit
                .unreviewed
                .contains(&format!("src/control/flight.rs::{name}"))
        );
    }
    let rendered = String::from_utf8(report)?;
    assert!(
        rendered
            .lines()
            .any(|row| row.contains("\tready\tsafety\t") && row.contains("if self.attempted"))
    );
    assert!(rendered.contains("\tadded_guard\tunreviewed\t"));
    Ok(())
}

#[test]
fn cuda_calls_do_not_relabel_the_consumer_or_hide_new_thresholds() -> Result<()> {
    let mut audit = Audit::default();
    let mut out = Vec::new();
    audit.scan(
        "kernels/pose.cuh",
        "
        __device__ bool mint(uchar4 p) {
            for (int i = 0; i < 3; ++i) {
                if (ink(p)) return true;
            }
            return false;
        }
        extern \"C\" __global__ void unchecked(int x) {
            if (x > 5) return;
        }
    ",
        &catalog(CATALOG)?,
        &mut out,
    )?;
    assert!(audit.unreviewed.contains("kernels/pose.cuh::unchecked"));
    let rendered = String::from_utf8(out)?;
    assert!(
        rendered
            .lines()
            .any(|row| row.contains("\tmint\tfallback\t") && row.contains("if (ink(p))"))
    );
    Ok(())
}

#[test]
fn duplicate_or_incomplete_reviews_fail_closed() {
    let row = CATALOG.lines().nth(1).unwrap();
    assert!(catalog(&format!("header\n{row}\n{row}")).is_err());
    assert!(catalog("header\nsource\tname\tlayout").is_err());
    assert!(catalog("header\nsource\tname\tfallback\tpx\t\twhy\ttest").is_err());
}
