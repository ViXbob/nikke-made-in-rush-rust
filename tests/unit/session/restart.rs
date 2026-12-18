use super::*;

fn result() -> Scene {
    let mut s = Scene::fixture(&[]);
    s.total_score = 162120;
    s.training_restart = 1;
    s
}

#[test]
fn never_restarts_an_unrecognized_or_changing_card() {
    assert!(
        Restart::new(Some(24))
            .advance(&result(), State::GameOver, Action::Wait, 1)
            .is_err()
    );
    let mut r = Restart::default();
    let mut s = result();
    assert_eq!(
        r.advance(&s, State::GameOver, Action::Wait, 1).unwrap(),
        Step::Wait
    );
    s.total_score += 1;
    assert!(r.advance(&s, State::GameOver, Action::Wait, 2).is_err());
    s.training_restart = 0;
    assert!(
        Restart::default()
            .advance(&s, State::GameOver, Action::Wait, 1)
            .is_err()
    );
    assert!(
        Restart::default()
            .advance(&result(), State::Running, Action::Wait, 1)
            .is_err()
    );
}

#[test]
fn clicks_once_then_requires_a_new_grounded_run() {
    let mut r = Restart::default();
    for i in 1..=12 {
        let step = r
            .advance(&result(), State::GameOver, Action::Wait, i * 16_667)
            .unwrap();
        assert_eq!(step, if i == 5 { Step::Click } else { Step::Wait });
    }
    let mut s = Scene::fixture(&[]);
    assert_eq!(
        r.advance(&s, State::Running, Action::Wait, 400_000)
            .unwrap(),
        Step::Wait
    );
    s.hp = 99;
    s.fragments = 0;
    assert_eq!(
        r.advance(&s, State::Suspended, Action::Wait, 500_000)
            .unwrap(),
        Step::Wait
    );
    assert_eq!(
        r.advance(&s, State::Running, Action::Wait, 600_000)
            .unwrap(),
        Step::Arm
    );
    assert!(
        r.advance(&s, State::Running, Action::Wait, 15_000_000)
            .is_err()
    );
}

#[test]
fn physical_target_tracks_window_and_rejects_mismatched_bounds() {
    let rect = RECT {
        left: -1800,
        top: 70,
        right: 120,
        bottom: 1550,
    };
    let p = target(rect, (1920, 1480)).unwrap();
    assert_eq!((p.x, p.y), (-696, 1384));
    assert!(target(rect, (960, 740)).is_err());
}
