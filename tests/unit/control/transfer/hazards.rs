use super::*;

/// Check the proposed takeoff and prohibit a second press during the
/// recorded collision. The video cannot establish a new clearance.
pub(super) fn check(session: usize, run: usize, i: usize, d: &Decision) {
    let (jump, hit) = match (session, run) {
        (25, 4) => (6892, 6904),
        (26, 1) => (7824, 7836),
        (26, 5) => (7046, 7057),
        _ => return,
    };
    if i == jump {
        assert_eq!(d.action, Action::Jump);
        assert!(d.frame.grounded());
    } else if (jump + 1..=hit).contains(&i) {
        assert!(!d.action.press(), "second jump at {i}");
        if i == hit {
            assert!(!d.action.down())
        }
    }
}
