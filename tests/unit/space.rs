use super::*;

fn space(down: bool) -> RAWKEYBOARD {
    RAWKEYBOARD {
        VKey: VK_SPACE,
        Flags: if down { 0 } else { RI_KEY_BREAK as u16 },
        ..Default::default()
    }
}

#[test]
fn trigger_keeps_a_complete_tap_between_frames() {
    let timeline = Timeline::default();
    {
        let mut state = timeline.0.lock().unwrap();
        state.focus(true);
        state.input(space(true), 10);
    }
    // The key was already held at the end of warm-up.
    timeline.take();
    timeline.0.lock().unwrap().input(space(false), 120);
    assert!(!timeline.ready_on_press());
    {
        let mut state = timeline.0.lock().unwrap();
        state.input(space(true), 1000);
        state.input(space(false), 6500);
    }
    assert!(timeline.ready_on_press());
    assert_eq!(
        timeline.take(),
        (
            Some(false),
            vec![
                Change {
                    at_us: 1000,
                    down: true
                },
                Change {
                    at_us: 6500,
                    down: false
                },
            ]
        )
    );
    assert!(!timeline.ready_on_press());
}

#[test]
fn long_hold_ignores_repeat_and_preserves_state_across_frames() {
    let timeline = Timeline::default();
    {
        let mut state = timeline.0.lock().unwrap();
        state.focus(true);
        state.input(space(true), 100);
        state.input(space(true), 400100);
    }
    assert_eq!(
        timeline.take(),
        (
            Some(true),
            vec![Change {
                at_us: 100,
                down: true
            }]
        )
    );
    assert_eq!(timeline.take(), (Some(true), vec![]));
    timeline.0.lock().unwrap().input(space(false), 500100);
    assert_eq!(
        timeline.take(),
        (
            Some(false),
            vec![Change {
                at_us: 500100,
                down: false
            }]
        )
    );
}

#[test]
fn ignores_other_keys_and_resets_hold_on_focus_loss() {
    let timeline = Timeline::default();
    {
        let mut state = timeline.0.lock().unwrap();
        state.input(space(true), 1);
        state.focus(true);
        state.input(
            RAWKEYBOARD {
                VKey: 0x41,
                ..Default::default()
            },
            2,
        );
        state.input(space(true), 3);
        state.focus(false);
        state.input(space(false), 4);
    }
    assert_eq!(
        timeline.take(),
        (
            None,
            vec![Change {
                at_us: 3,
                down: true
            }]
        )
    );
    let mut state = timeline.0.lock().unwrap();
    state.focus(true);
    state.input(space(false), 5);
    assert!(!state.held);
    assert!(state.changes.is_empty());
}
