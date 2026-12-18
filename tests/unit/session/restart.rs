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
    let mut start = Restart::from_menu();
    let frame = |start: &mut Restart, scene: &Scene, now| {
        start.advance(scene, State::Suspended, Action::Wait, now)
    };
    assert!(frame(&mut Restart::default(), &title, 0).is_err());
    assert!(frame(&mut Restart::from_menu(), &result(), 0).is_err());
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
        let mut start = Restart::from_menu();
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
}
