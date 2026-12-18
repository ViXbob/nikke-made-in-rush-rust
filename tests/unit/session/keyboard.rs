use super::*;

#[test]
fn space_uses_the_same_scan_code_for_press_and_release() {
    let scan = scan_code(VK_SPACE).unwrap();
    assert_eq!(scan, 0x39);
    let down = event(scan, true);
    let up = event(scan, false);
    assert_eq!((down.wVk, up.wVk), (0, 0));
    assert_eq!((down.wScan, up.wScan), (scan, scan));
    assert_eq!(down.dwFlags, KEYEVENTF_SCANCODE);
    assert_eq!(up.dwFlags, KEYEVENTF_SCANCODE | KEYEVENTF_KEYUP);
}

#[test]
fn supported_keys_cannot_overlap_the_arm_and_stop_keys() {
    assert_eq!(binding("Space"), Ok(VK_SPACE));
    assert_eq!(binding("j"), Ok(u16::from(b'J')));
    for key in ["F8", "F12", "CTRL", "", "Shift+J"] {
        assert!(binding(key).is_err());
    }
}

fn frame(t: u64, action: Action) -> Signal {
    Signal {
        now: t,
        captured: t,
        focused: true,
        emergency: false,
        arm: Arm::Hotkey(false),
        busy: false,
        state: State::Running,
        action,
    }
}

fn arm(gate: &mut Gate<impl FnMut(bool) -> Result<()>>) {
    gate.apply(frame(1, Action::Wait)).unwrap();
    gate.apply(Signal {
        arm: Arm::Hotkey(true),
        ..frame(2, Action::Wait)
    })
    .unwrap();
}

#[test]
fn restart_requires_enabled_focused_idle_input() {
    for (enabled, focused, busy, state) in [
        (false, true, false, State::Running),
        (true, false, false, State::Running),
        (true, true, true, State::Running),
        (true, true, false, State::GameOver),
        (true, true, false, State::Running),
    ] {
        let mut gate = Gate::new(enabled, |_| panic!("arming sent a key"));
        gate.apply(Signal {
            arm: Arm::Restart,
            focused,
            busy,
            state,
            ..frame(1, Action::Wait)
        })
        .unwrap();
        assert_eq!(
            gate.armed(),
            enabled && focused && !busy && state == State::Running
        );
    }
}

#[test]
fn default_preview_never_emits_even_with_hotkey() {
    let mut gate = Gate::new(false, |_| panic!("preview sent a key"));
    arm(&mut gate);
    assert!(!gate.armed());
    gate.apply(frame(3, Action::Jump)).unwrap();
    gate.apply(frame(4, Action::Hold)).unwrap();
    gate.apply(frame(5, Action::Release)).unwrap();
}

#[test]
fn arm_requires_a_fresh_edge_and_an_idle_focused_frame() {
    let mut gate = Gate::new(true, |_| panic!("unexpected input"));
    gate.apply(Signal {
        arm: Arm::Hotkey(true),
        ..frame(1, Action::Wait)
    })
    .unwrap();
    assert!(!gate.armed());
    for (i, mut s) in [
        Signal {
            focused: false,
            ..frame(3, Action::Wait)
        },
        Signal {
            busy: true,
            ..frame(5, Action::Wait)
        },
        Signal {
            state: State::Jumping,
            ..frame(7, Action::Hold)
        },
        Signal {
            state: State::Suspended,
            ..frame(9, Action::Wait)
        },
        Signal {
            now: 200_000,
            ..frame(11, Action::Wait)
        },
    ]
    .into_iter()
    .enumerate()
    {
        gate.apply(frame(2 + 2 * i as u64, Action::Wait)).unwrap();
        s.arm = Arm::Hotkey(true);
        gate.apply(s).unwrap();
        assert!(!gate.armed());
    }
}

#[test]
fn watchdog_releases_once_and_latches_stop_without_another_frame() {
    for (now, focused, emergency) in [(4, false, false), (200_000, true, false), (4, true, true)] {
        let mut emitted = Vec::new();
        {
            let mut gate = Gate::new(true, |d| {
                emitted.push(d);
                Ok(())
            });
            arm(&mut gate);
            assert!(gate.armed());
            gate.apply(frame(3, Action::Grapple)).unwrap();
            let press = gate.last_key.unwrap();
            assert!(press.down);
            gate.poll(now, focused, emergency).unwrap();
            assert!(gate.stop.is_some());
            let release = gate.last_key.unwrap();
            assert!(!release.down && release.at_us >= press.at_us);
            gate.apply(frame(5, Action::Jump)).unwrap();
        }
        assert_eq!(emitted, [true, false]);
    }
}

#[test]
fn cleanup_on_suspension_stale_capture_results_or_drop() {
    for state in [
        State::Suspended,
        State::GameOver,
        State::Grappling,
        State::Jumping,
    ] {
        let mut emitted = Vec::new();
        {
            let mut gate = Gate::new(true, |d| {
                emitted.push(d);
                Ok(())
            });
            arm(&mut gate);
            gate.apply(frame(3, Action::Jump)).unwrap();
            gate.apply(frame(4, Action::Hold)).unwrap();
            if state != State::Jumping {
                let mut s = Signal {
                    state,
                    ..frame(5, Action::Hold)
                };
                if state == State::Grappling {
                    s.captured = 4;
                }
                gate.apply(s).unwrap();
                assert!(!gate.held());
            }
        }
        assert_eq!(emitted, [true, false]);
    }
}

#[test]
fn failed_up_is_retried_and_failed_down_is_not_owned() {
    let mut events = Vec::new();
    {
        let mut gate = Gate::new(true, |down| {
            events.push(down);
            ensure!(events.len() != 2, "rejected");
            Ok(())
        });
        arm(&mut gate);
        gate.apply(frame(3, Action::Jump)).unwrap();
        assert!(gate.apply(frame(4, Action::Release)).is_err());
        assert!(gate.held());
        assert!(gate.last_key.unwrap().down);
    }
    assert_eq!(events, [true, false, false]);
    let mut gate = Gate::new(true, |_| anyhow::bail!("rejected"));
    arm(&mut gate);
    assert!(gate.apply(frame(3, Action::Jump)).is_err());
    assert!(gate.last_key.is_none());
}
