use super::*;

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
