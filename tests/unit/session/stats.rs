use super::KeyStats;
use crate::recording::{Change, Sample};

#[test]
fn key_stats_include_taps_between_frames_and_exclude_unfocused_samples() {
    let mut stats = KeyStats::default();
    // A complete tap and another press arrive before the same observation.
    for (t, space, events) in [
        (100, None, vec![]),
        (200, Some(false), vec![]),
        (
            300,
            Some(true),
            vec![(230, true), (250, false), (275, true)],
        ),
        (400, Some(true), vec![]),
        (500, Some(false), vec![(450, false)]),
        (600, None, vec![]),
    ] {
        stats.observe(&Sample {
            timestamp_us: t - 10,
            observed_us: t,
            space,
            changes: events
                .into_iter()
                .map(|(at_us, down)| Change { at_us, down })
                .collect(),
            ..Sample::default()
        });
    }
    assert_eq!(
        (stats.focused, stats.down, stats.presses, stats.releases),
        (4, 2, 2, 2)
    );
}
