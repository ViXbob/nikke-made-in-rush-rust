use super::*;

#[test]
fn historical_review_binds_both_streams_and_detector_versions() -> Result<()> {
    let mut seen = std::collections::BTreeSet::new();
    for line in CHECKS.lines().skip(1) {
        let row: Vec<_> = line.split(',').collect();
        assert_eq!(row.len(), 7);
        assert!(seen.insert(row[0]));
        let source = row[1].parse()?;
        Review::new(source, row[2])?.finish(row[3], false)?;
        assert!(Review::new(source, row[2])?.finish(row[2], false).is_err());
        assert!(Review::new(source ^ 1, row[2]).is_err());
        assert!(Review::new(model::detector(), row[2]).is_err());
        assert!(Review::new(source, row[3]).is_err());
    }
    assert_eq!(seen.len(), 63);
    Ok(())
}

#[test]
fn a_count_change_needs_an_actual_hook_and_a_reviewed_log() -> Result<()> {
    let mut r = Review {
        expected: Some("ok"),
        added: 1,
    };
    let scene = |kind| {
        Scene::fixture(&[crate::vision::Mark {
            kind,
            ..Default::default()
        }])
    };
    let hook = scene(kind::HOOK);
    assert!(r.count(0, 0, &scene(kind::ANCHOR)).is_err());
    assert!(r.count(0, usize::MAX, &hook).is_err());
    let mut current = Review::new(model::detector(), "other")?;
    assert!(current.count(0, 0, &hook).is_err());
    r.count(1, 0, &hook)?;
    assert!(r.count(2, 0, &hook).is_err());
    r.finish("ok", true)
}
