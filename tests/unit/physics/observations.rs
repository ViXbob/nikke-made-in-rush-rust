use super::*;

fn airborne(i: usize) -> Frame {
    Frame {
        t: i as f64 / 60.,
        active: true,
        feet: Some((280, 455)),
        face: Some((292, 424)),
        ..Frame::default()
    }
}

fn contact(i: usize) -> Frame {
    Frame {
        feet: Some((290, 590)),
        face: Some((297, 540)),
        support: Some((240, 600)),
        ..airborne(i)
    }
}

fn press(index: usize) -> Press {
    Press {
        index,
        time: (index as f64 - 0.5) / 60.,
        release: None,
    }
}

#[test]
fn rapid_taps_cannot_share_a_hook_confirmation() {
    let mut frames: Vec<_> = (0..12).map(airborne).collect();
    for i in 0..3 {
        frames[3 + i].hook = Some((450 - 10 * i as i32, 288));
    }
    let events = [press(1), press(2)];
    let trials = label(&frames, &events);
    assert_eq!(trials[0].action, Action::Unconfirmed);
    assert_eq!(trials[1].action, Action::Grapple);
    assert_eq!(trials[1].start, Some(5));
}

#[test]
fn transfer_needs_a_settled_hook_and_a_landing_needs_support() {
    let mut frames: Vec<_> = (0..95).map(airborne).collect();
    frames[0] = contact(0);
    frames[1].face = Some((282, 533));
    frames[1].motion.speed = Some(600.);
    for i in 0..3 {
        frames[21 + i].hook = Some((445 - 10 * i as i32, 288));
        frames[60 + i] = contact(60 + i);
        frames[60 + i].support = None;
        frames[85 + i] = contact(85 + i);
    }
    let events = [press(1), press(18)];
    let trials = label(&frames, &events);
    assert_eq!(trials[0].start, Some(0));
    assert_eq!(trials[0].speed(&frames), None);
    assert_eq!(trials[0].outcome, "transfer");
    assert_eq!(trials[0].landing, None);
    assert_eq!(trials[1].start, Some(23));
    assert_eq!(trials[1].landing, Some(85));
    frames[22].hook = Some((435, 315));
    assert_eq!(label(&frames, &events)[1].action, Action::Unconfirmed);
}

#[test]
fn a_missing_interval_excludes_world_travel_but_keeps_contact_time() {
    let mut frames: Vec<_> = (0..35).map(airborne).collect();
    frames[0] = contact(0);
    frames[1].face = Some((282, 533));
    for (i, f) in frames.iter_mut().enumerate() {
        if i >= 31 {
            *f = contact(i);
        }
        f.motion.step = Some(10);
    }
    let t = &label(&frames, &[press(1)])[0];
    assert_eq!(t.observed_travel(&frames), Some(310.));
    frames[15].motion.step = None;
    assert_eq!(t.observed_travel(&frames), None);
    assert!(t.duration(&frames).is_some());
    frames[20].active = false;
    assert_eq!(label(&frames, &[press(1)])[0].outcome, "interrupted");
}
