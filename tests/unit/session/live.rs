use super::*;

#[test]
fn brief_focus_changes_reset_the_early_stop_timer() {
    let now = Instant::now();
    let mut away = None;
    let mut check = |seconds, focus| {
        away_for_five_seconds(&mut away, now + Duration::from_secs(seconds), focus)
    };
    assert!(!check(0, false));
    assert!(!check(4, true));
    assert!(!check(5, false));
    assert!(!check(9, false));
    assert!(check(10, false));
}

#[test]
fn paces_144_hz_without_drift_or_repeated_timestamps() {
    let mut gate = Cadence::default();
    let mut stats = Stats::default();
    let accepted = (0..144)
        .filter(|i| gate.take(i * 1_000_000 / 144, &mut stats))
        .count();
    assert_eq!(accepted, 60);
    assert!(!gate.take(143 * 1_000_000 / 144, &mut stats));
    assert!(!gate.take(1, &mut stats));
    assert_eq!(stats.stale, 2);
}

#[test]
fn accepts_60_hz_and_skips_missed_slots() {
    let mut gate = Cadence::default();
    let mut stats = Stats::default();
    for t in [0, 16666, 33333, 50002, 100000] {
        assert!(gate.take(t, &mut stats));
    }
    assert!(!gate.take(100100, &mut stats));
}
