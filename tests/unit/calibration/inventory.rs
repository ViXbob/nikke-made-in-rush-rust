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
    let mut consumers = BTreeSet::new();
    for row in report.lines().skip(1) {
        let fields = row.split('\t').collect::<Vec<_>>();
        assert_eq!(fields.len(), 9, "{row}");
        consumers.insert((fields[0], fields[2]));
    }
    for ((file, name), rule) in catalog(CATALOG)? {
        assert!(Path::new(file).is_file(), "unknown source {file}");
        assert!(
            name == "module" || consumers.contains(&(file, name)),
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
