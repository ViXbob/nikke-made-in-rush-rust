use super::*;

fn result() -> Scene {
    let mut s = Scene::fixture(&[]);
    s.total_score = 162120;
    s.training_restart = 1;
    s
}

#[test]
fn start_requires_five_title_frames_and_never_clicks_twice() {
    let mut title = Scene::fixture(&[]);
    title.fragments = -1;
    title.menu = menu::TITLE;
    let mut start = Restart::automatic();
    let frame = |start: &mut Restart, scene: &Scene, now| {
        start.advance(scene, State::Suspended, Action::Wait, now)
    };
    assert!(frame(&mut Restart::default(), &title, 0).is_err());
    assert!(frame(&mut Restart::automatic(), &result(), 0).is_err());
    for i in 1..=12 {
        let step = frame(&mut start, &title, i * 16_667).unwrap();
        assert_eq!(
            step,
            if i == 5 {
                Step::Click(Button::Start)
            } else {
                Step::Wait
            }
        );
    }
    assert!(frame(&mut start, &title, 6_000_000).is_err());
}

#[test]
fn menu_batch_requires_the_previous_training_result_for_every_repeat() {
    use super::super::PlayOptions;
    use clap::{Args, FromArgMatches};
    let args = PlayOptions::augment_args(clap::Command::new("play"))
        .try_get_matches_from([
            "play",
            "--send-input",
            "--start",
            "--runs",
            "5",
            "--stop-score",
            "500000",
        ])
        .unwrap();
    let options = PlayOptions::from_arg_matches(&args).unwrap();
    assert_eq!((options.runs, options.stop_score), (Some(5), Some(500_000)));
    assert_eq!(options.startup(None).unwrap().phase, Phase::Identify);
    let card = result();
    let mut title = Scene::fixture(&[]);
    title.fragments = -1;
    title.menu = menu::TITLE;
    let next = || options.startup(Some(card.total_score)).unwrap();
    assert!(
        next()
            .advance(&title, State::Suspended, Action::Wait, 1)
            .is_err()
    );
    let mut changed = card.clone();
    changed.total_score += 1;
    assert!(
        next()
            .advance(&changed, State::GameOver, Action::Wait, 1)
            .is_err()
    );
    let mut unverified = card.clone();
    unverified.training_restart = 0;
    assert!(
        next()
            .advance(&unverified, State::GameOver, Action::Wait, 1)
            .is_err()
    );
    let mut repeat = next();
    for i in 1..=5 {
        let step = repeat
            .advance(&card, State::GameOver, Action::Wait, i * 16_667)
            .unwrap();
        assert_eq!(
            step,
            if i == 5 {
                Step::Click(Button::Restart)
            } else {
                Step::Wait
            }
        );
    }
}

#[test]
fn automatic_entry_recognizes_training_but_does_not_switch_away_from_a_card() {
    let mut start = Restart::automatic();
    let card = result();
    for i in 1..=5 {
        let step = start
            .advance(&card, State::GameOver, Action::Wait, i * 16_667)
            .unwrap();
        assert_eq!(
            step,
            if i == 5 {
                Step::Click(Button::Restart)
            } else {
                Step::Wait
            }
        );
    }
    let mut unverified = card.clone();
    unverified.training_restart = 0;
    assert!(
        Restart::automatic()
            .advance(&unverified, State::GameOver, Action::Wait, 0)
            .is_err()
    );
    let mut start = Restart::automatic();
    start
        .advance(&card, State::GameOver, Action::Wait, 0)
        .unwrap();
    let mut title = Scene::fixture(&[]);
    title.fragments = -1;
    title.menu = menu::TITLE;
    assert!(
        start
            .advance(&title, State::Suspended, Action::Wait, 16_667)
            .is_err()
    );
}

#[test]
fn auto_resume_closes_pause_once_and_waits_for_idle_grounded_play() {
    let mut pause = Scene::fixture(&[]);
    pause.fragments = -1;
    pause.menu = menu::PAUSE;
    let mut start = Restart::automatic();
    let frame = |s: &mut Restart, scene: &Scene, i: u64| {
        s.advance(scene, State::Suspended, Action::Wait, i * 16_667)
    };
    for mut strict in [Restart::new(None), Restart::new(Some(45_000))] {
        assert!(frame(&mut strict, &pause, 1).is_err());
    }
    let mut title = pause.clone();
    title.menu = menu::TITLE;
    for i in 1..5 {
        assert_eq!(frame(&mut start, &title, i).unwrap(), Step::Wait);
    }
    for i in 5..=14 {
        let step = frame(&mut start, &pause, i).unwrap();
        assert_eq!(
            step,
            if i == 9 {
                Step::Click(Button::Resume)
            } else {
                Step::Wait
            }
        );
    }
    let mut playing = Scene::fixture(&[]);
    playing.hp = 40;
    playing.fragments = 2;
    assert_eq!(frame(&mut start, &playing, 15).unwrap(), Step::Wait);
    assert_eq!(
        start
            .advance(&playing, State::Jumping, Action::Jump, 300_000)
            .unwrap(),
        Step::Wait
    );
    assert_eq!(
        start
            .advance(&playing, State::Running, Action::Wait, 400_000)
            .unwrap(),
        Step::Arm
    );
    assert!(
        Restart::automatic()
            .advance(&playing, State::Running, Action::Wait, 400_000)
            .is_err()
    );
}

#[test]
fn settings_needs_five_stable_frames_before_one_click_and_grounded_arming() {
    let mut title = Scene::fixture(&[]);
    title.fragments = -1;
    title.menu = menu::TITLE;
    let mut settings = title.clone();
    settings.menu = menu::SETTINGS;
    let mut ready = Scene::fixture(&[]);
    ready.hp = 100;
    ready.fragments = 0;
    let mut blank = settings.clone();
    blank.menu = 0;
    for from_title in [true, false] {
        let mut start = Restart::automatic();
        let mut frame = |scene: &Scene, now| {
            start
                .advance(scene, State::Suspended, Action::Wait, now)
                .unwrap()
        };
        if from_title {
            for i in 1..=4 {
                assert_eq!(frame(&title, i * 16_667), Step::Wait);
            }
            assert_eq!(frame(&title, 83_335), Step::Click(Button::Start));
            assert_eq!(frame(&settings, 150_000), Step::Wait);
            for i in 1..=4 {
                assert_eq!(frame(&settings, 600_000 + i * 16_667), Step::Wait);
            }
            assert_eq!(frame(&blank, 700_000), Step::Wait);
        }
        for i in 1..=4 {
            assert_eq!(frame(&settings, 800_000 + i * 16_667), Step::Wait);
        }
        assert_eq!(
            frame(&settings, 900_000),
            Step::Click(Button::SettingsStart)
        );
        assert_eq!(frame(&settings, 950_000), Step::Wait);
        assert_eq!(frame(&blank, 1_000_000), Step::Wait);
        assert_eq!(
            start
                .advance(&ready, State::Running, Action::Wait, 2_000_000)
                .unwrap(),
            Step::Arm
        );
    }
}

#[test]
fn stationary_returns_only_a_verified_score_and_rechecks_it_before_restart() {
    assert_eq!(
        result_after_stop(true, "stationary", || Ok(None)).unwrap(),
        None
    );
    let verified = result_after_stop(true, "stationary", || Ok(Some(83_330))).unwrap();
    assert_eq!(verified, Some(83_330));
    let mut card = result();
    assert!(
        Restart::new(verified)
            .advance(&card, State::GameOver, Action::Wait, 1)
            .is_err()
    );
    card.total_score = 83_330;
    let mut next = Restart::new(verified);
    for i in 1..=5 {
        let step = next
            .advance(&card, State::GameOver, Action::Wait, i * 16_667)
            .unwrap();
        assert_eq!(
            step,
            if i < 5 {
                Step::Wait
            } else {
                Step::Click(Button::Restart)
            }
        );
    }
}

#[test]
fn safety_stops_and_manual_sessions_never_request_a_followup_score() {
    for (automatic, reason) in [
        (true, "emergency stop"),
        (true, "focus lost"),
        (true, "capture stalled"),
        (true, "time limit"),
        (true, "stale"),
        (true, "no-takeoff"),
        (false, "stationary"),
        (false, "result screen"),
    ] {
        let score = result_after_stop(automatic, reason, || {
            panic!("unexpected check for {reason}")
        })
        .unwrap();
        assert_eq!(score, None);
    }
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
        assert_eq!(
            step,
            if i == 5 {
                Step::Click(Button::Restart)
            } else {
                Step::Wait
            }
        );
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
    let p = target(rect, (1920, 1480), Button::Restart).unwrap();
    assert_eq!((p.x, p.y), (-696, 1384));
    assert!(target(rect, (960, 740), Button::Restart).is_err());
    let p = target(rect, (1920, 1480), Button::Start).unwrap();
    assert_eq!((p.x, p.y), (-840, 1190));
    let p = target(rect, (1920, 1480), Button::SettingsStart).unwrap();
    assert_eq!((p.x, p.y), (-840, 1438));
    let p = target(rect, (1920, 1480), Button::Resume).unwrap();
    assert_eq!((p.x, p.y), (-512, 616));
}
