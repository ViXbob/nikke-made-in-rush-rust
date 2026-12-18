use anyhow::Result;

use super::KeyStats;
use crate::recording::Replay;

#[test]
#[ignore = "requires the local four-second space-validation.rush clip"]
fn manual_space_events() -> Result<()> {
    let mut replay = Replay::open(std::path::Path::new("recordings/space-validation.rush"))?;
    assert!(!replay.legacy);
    let mut stats = KeyStats::default();
    let mut held = false;
    let mut last = 0;
    while let Some(sample) = replay.next(None)? {
        if stats.focused == 0 {
            assert!(sample.changes.first().is_some_and(|event| event.down));
        }
        for change in &sample.changes {
            assert_ne!(held, change.down);
            assert!(last < change.at_us && change.at_us <= sample.observed_us);
            last = change.at_us;
            held = change.down;
        }
        assert_eq!(sample.space, Some(held), "frame {}", stats.focused);
        stats.observe(&sample);
    }
    assert_eq!((stats.focused, stats.down), (240, 100));
    assert_eq!((stats.presses, stats.releases), (7, 6));
    assert!(held);
    Ok(())
}
