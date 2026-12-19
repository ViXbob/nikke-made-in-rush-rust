use super::*;
#[test]
fn scene_labels_are_unique_and_exclude_unobservable_samples() {
    let mut frames = std::collections::BTreeSet::new();
    let mut n = 0;
    for row in SCENES.lines().skip(1) {
        let cols: Vec<_> = row.split(',').collect();
        assert_eq!(cols.len(), 5);
        assert_eq!(cols[3].len(), 3);
        for (j, b) in cols[3].bytes().enumerate() {
            observed(b).unwrap();
            let i = cols[2].parse::<usize>().unwrap() + 5 * j - 5;
            assert!(frames.insert((cols[0], cols[1], i)));
            n += usize::from(cols[4] == "uniform");
        }
    }
    assert_eq!(n, 300);
    assert_eq!(observed(b'?').unwrap(), None);
    assert_eq!(observed(b'b').unwrap(), Some([true, true]));
    assert!(observed(b'!').is_err());
}

#[test]
fn contact_fit_excludes_later_sessions_and_unmeasured_poses() {
    let mut review = Review::default();
    for (session, residual, hit) in [
        (29, Some([7., 3.]), true),
        (29, None, true),
        (29, Some([48., 6.]), false),
        (30, Some([50., 90.]), true),
    ] {
        review.contact.push(Contact {
            session,
            run: 1,
            frame: 1,
            kind: 0,
            hit,
            residual,
        });
    }
    let pad = review.fit(29).unwrap();
    assert_eq!(pad, [7., 3.]);
    let by_session = review.evaluate(pad);
    assert_eq!(by_session[&29], [1, 0, 0, 1, 1]);
    assert_eq!(by_session[&30], [0, 1, 0, 0, 0]);
}
