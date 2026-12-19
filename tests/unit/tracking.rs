use super::*;

#[test]
fn briefly_hidden_objects_reuse_ids_only_at_consistent_positions() {
    let size = Size {
        width: 960,
        height: 740,
    };
    let mark = |kind, x, y| Mark {
        kind,
        left: x - 5,
        right: x + 5,
        top: y - 5,
        bottom: y + 5,
        ..Mark::default()
    };
    for kind in [
        GOLD, CHOCOLATE, OBSTACLE, ANCHOR, LASER, PLAYER, FEET, HEALING,
    ] {
        let pose = matches!(kind, PLAYER | FEET | HEALING);
        let at = |i| {
            if pose {
                mark(kind, 286, 390 + 10 * i)
            } else {
                mark(kind, 600 - 10 * i, 420)
            }
        };
        let mut tr = Tracker::default();
        tr.observe(&[at(0)], size, 1);
        tr.observe(&[at(1)], size, 16_001);
        tr.observe(&[], size, 32_001);
        tr.observe(&[], size, 48_001);
        assert!(tr.tracks.is_empty());
        tr.observe(&[at(4), at(4)], size, 64_001);
        assert_eq!((tr.tracks[0].id, tr.tracks[1].id), (1, 2));
        assert_eq!(
            tr.tracks[0].velocity,
            Some(if pose { (0, 625) } else { (-625, 0) })
        );
    }
    for (x, t) in [(608, 48_001), (570, 79_000)] {
        let mut tr = Tracker::default();
        tr.observe(&[mark(GOLD, 600, 420)], size, 1);
        tr.observe(&[mark(GOLD, 590, 420)], size, 16_001);
        tr.observe(&[], size, 32_001);
        tr.observe(&[mark(GOLD, x, 420)], size, t);
        assert_ne!(tr.tracks[0].id, 1);
    }
}

#[test]
fn associates_coins_once_and_resets_after_a_gap() {
    let size = Size {
        width: 960,
        height: 740,
    };
    let coin = |x| Mark {
        kind: GOLD,
        left: x,
        right: x + 35,
        ..Default::default()
    };
    let mut tracker = Tracker::default();
    tracker.observe(&[coin(350), coin(388)], size, 1000);
    tracker.observe(&[coin(339), coin(377), coin(415)], size, 21000);
    assert_eq!(
        tracker.tracks.iter().map(|t| t.id).collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
    assert_eq!(tracker.scroll, Some(-550));
    tracker.observe(&[coin(330)], size, 150000);
    assert_eq!(tracker.tracks[0].id, 4);
    assert_eq!(tracker.scroll, None);
    tracker.observe(&[], size, 166667);
    assert!(tracker.tracks.is_empty());
}
