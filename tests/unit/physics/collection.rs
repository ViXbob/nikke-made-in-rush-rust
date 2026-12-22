use super::*;

#[test]
fn continuous_tip_and_probability_across_old_band_edges() {
    let (mut cast, mut p) = example();
    p.collection = Some(Study::CURRENT);
    cast.ticks = 7;
    cast.speed = 852.1527;
    cast.pose = 9;
    cast.response = [0.66, 0.335, 0.005];
    for y in [250., 280., 300., 310., 340., 355., 370., 400.] {
        let a = trajectory::geometry(y - 0.0001);
        let b = trajectory::geometry(y + 0.0001);
        assert!(
            (a.0 - b.0).abs() < 0.001 && (a.1 - b.1).abs() < 0.001 && (a.2 - b.2).abs() < 0.001
        );
        let target = mark(CHOCOLATE, 536, y as i32 + 4);
        cast.projected = Some(y - 0.0001);
        let lower = cast.probability(target, p, 0.);
        cast.projected = Some(y + 0.0001);
        assert!((lower - cast.probability(target, p, 0.)).abs() < 0.0001);
    }
    assert!((trajectory::geometry(300.).0 + 49.248618649429034).abs() < 1e-9);
}

#[test]
fn forecast_tracks_world_steps_without_changing_current_height() {
    let (cast, _) = example();
    let motion = Some(trajectory::Motion {
        drop: 10.,
        feet: 313,
    });
    assert_eq!(trajectory::heights(cast, motion, 0.2, 0), [cast.face; 3]);
    for world in 1..=18 {
        let [low, mid, high] = trajectory::heights(cast, motion, 0.2, world);
        assert!(low.is_finite() && low < mid && mid < high && high.is_finite());
    }
    let baseline =
        cast.face + cast.curve.feet_y(cast.elapsed + 1. / 60.) - cast.curve.feet_y(cast.elapsed);
    for y in trajectory::heights(cast, None, 0.2, 1) {
        assert!((y - baseline).abs() < 1e-8);
    }
    for jump in 1..=4 {
        for group in 0..3 {
            let row = trajectory::transition(jump, group);
            assert!(row.iter().all(|p| (0. ..=1.).contains(p)));
            assert!((row.iter().sum::<f64>() - 1.).abs() < 1e-12);
        }
    }
}

#[test]
fn conditional_reach_matches_offline_fit_and_uses_each_lag_once() {
    let (mut cast, mut profile) = example();
    profile.collection = Some(Study::CURRENT);
    cast.face = 250.;
    cast.pose = -34;
    cast.speed = 744.4603;
    let item = mark(CHOCOLATE, 539, 227);
    let expected = [0.2979851426071958, 0.7957528198446234, 0.9739712119375811];
    let mut total = 0.;
    for (i, p) in expected.iter().enumerate() {
        let mut last = 0.;
        for ticks in 3..=TICKS {
            cast.ticks = ticks;
            let (prob, tick) = cast.contact(item, i + 1, profile, 0.);
            assert!(prob >= last && prob <= 1. && tick <= ticks);
            last = prob;
        }
        assert!((last - p).abs() < 1e-9);
        total += p * cast.response[i];
    }
    assert!((cast.probability(item, profile, 0.) - total).abs() < 1e-9);
    assert!(cast.probability(mark(GOLD, 539, 227), profile, 0.) > total);
    assert_eq!(cast.probability(mark(GOLD, 730, 500), profile, 0.), 0.);
    profile.collection = Some(Study::TIMED);
    assert!((cast.probability(item, profile, 0.) - 0.94).abs() < 1e-9);
}

#[test]
fn invalid_distance_slopes_are_rejected() {
    for value in [f64::NAN, f64::INFINITY, 0., 1.] {
        let mut m = crate::model::ModelSnapshot::builtin().unwrap();
        m.enable_collection().unwrap();
        m.physics
            .collection
            .as_mut()
            .unwrap()
            .conditional
            .as_mut()
            .unwrap()
            .0[1] = value;
        assert!(m.validate().is_err());
    }
}

#[test]
fn extrapolation_cost_is_continuous_and_never_rejects_a_pose() {
    let height = Study::CURRENT.height.unwrap();
    assert!(height.valid());
    assert_eq!(height.penalty(250.), 0.);
    assert_eq!(height.penalty(424.), 0.);
    assert!(height.penalty(223.) > height.penalty(249.));
    assert!(height.penalty(249.) > 0.);
    assert_eq!(height.penalty(249.), height.penalty(425.));
    let (mut cast, mut p) = example();
    cast.face = 223.;
    let target = mark(GOLD, 440, 193);
    p.collection = Some(Study::CURRENT);
    let adjusted = cast.probability(target, p, 0.);
    p.collection.as_mut().unwrap().height = None;
    assert!(adjusted > 0. && adjusted < cast.probability(target, p, 0.));
}

fn mark(kind: i32, x: i32, y: i32) -> Mark {
    Mark {
        kind,
        left: x - 10,
        right: x + 11,
        top: y - 10,
        bottom: y + 11,
        quality: 90,
    }
}
fn example() -> (Cast, Profile) {
    let p = crate::model::ModelSnapshot::builtin().unwrap().physics;
    let curve = crate::physics::forecast::Flight::swing(606., 415, None, None)
        .unwrap()
        .curve;
    (
        Cast {
            ticks: TICKS,
            projected: None,
            face: 281.,
            pose: 0,
            speed: 606.,
            elapsed: curve.seconds - 0.248,
            curve,
            response: [0.2, 0.7, 0.1],
            hp: 80,
            shield: false,
        },
        p,
    )
}

#[test]
fn manual_one_1496_rope_reaches_the_raised_block() {
    let (cast, p) = example();
    let block: Vec<_> = [495, 533, 572]
        .into_iter()
        .flat_map(|x| [226, 265, 303].map(|y| mark(GOLD, x, y)))
        .collect();
    let reward = cast.reward(&Scene::fixture(&block), p, 0.);
    // Six positions disappear from the original 3 x 3 block. Other
    // pickups on Ade's own path also contribute to the HUD delta.
    assert!((reward.gold - 6. * 0.94).abs() < 1e-8);
    assert!((reward.coins - 282.).abs() < 1e-8);
    assert_eq!(reward.props, 0.);
    assert_eq!(distance([3., 4.], [0., 0.], [6., 8.]), 0.);
    assert_eq!(distance([9., 12.], [0., 0.], [6., 8.]), 5.);
}

#[test]
fn counts_a_coin_once_across_steps_and_response_delays() {
    let (mut cast, p) = example();
    let row = Scene::fixture(&[
        mark(SILVER, 495, 226),
        mark(GOLD, 572, 303),
        mark(GOLD, 500, 573),
    ]);
    let result = cast.reward(&row, p, 0.);
    assert_eq!(result.gold, 0.);
    assert!((result.silver - 0.94).abs() < 1e-8);
    assert!((result.coins - 0.94 * p.silver).abs() < 1e-8);
    let one = Scene::fixture(&[mark(GOLD, 495, 226)]);
    cast.response = [1., 0., 0.];
    assert!((cast.reward(&one, p, 0.).gold - 0.94).abs() < 1e-8);
    let mut predicted = mark(GOLD, 495, 226);
    predicted.quality = 0;
    assert_eq!(
        cast.reward(&Scene::fixture(&[predicted]), p, 0.).total(),
        0.
    );
}

#[test]
fn power_ups_use_score_equivalents_without_counting_wasted_hp_or_duplicate_shields() {
    let (mut cast, p) = example();
    let items = Scene::fixture(&[
        mark(CHOCOLATE, 495, 226),
        mark(MAGNET, 495, 265),
        mark(SHIELD, 533, 226),
        mark(SHIELD, 533, 265),
        mark(FRAGMENT, 495, 303),
    ]);
    cast.hp = 99;
    let value = cast.reward(&items, p, 0.);
    let fit = p.measured.unwrap();
    assert_eq!(value.coins, 0.);
    assert!((value.heal - 0.94 * p.silver * fit.hp_silver).abs() < 1e-7);
    assert!((value.shield - 0.94 * p.damage * p.silver * fit.hp_silver).abs() < 1e-7);
    assert!(value.fragment > 0. && value.magnet > 0.);
    cast.hp = 100;
    cast.shield = true;
    let full = cast.reward(&items, p, 0.);
    assert_eq!(full.heal + full.shield, 0.);
    assert_eq!(full.total(), full.fragment + full.magnet);
}

fn current() -> (Cast, Profile) {
    let (cast, mut profile) = example();
    profile.collection = Some(Study::ALL);
    (cast, profile)
}

#[test]
fn disabled_components_preserve_exact_ties() {
    let (mut cast, mut p) = example();
    let mut scene = Scene::fixture(&[
        mark(GOLD, 495, 226),
        mark(SILVER, 533, 226),
        mark(CHOCOLATE, 495, 265),
        mark(SHIELD, 495, 303),
        mark(FRAGMENT, 533, 265),
        mark(MAGNET, 572, 226),
    ]);
    for n in 0..=4 {
        scene.fragments = n;
        for hp in [5, 92, 99, 100] {
            cast.hp = hp;
            for delay in [0., 1. / 60.] {
                p.collection = None;
                let old = cast.reward(&scene, p, delay);
                p.collection = Some(Study::default());
                let new = cast.reward(&scene, p, delay);
                assert_eq!(
                    (old.total(), old.coins, old.props),
                    (new.total(), new.coins, new.props)
                );
            }
        }
    }
}

#[test]
fn marginal_hp_depends_on_speed_survival_and_remaining_capacity() {
    let (mut cast, p) = current();
    let scene = Scene::fixture(&[]);
    let values = |cast: &Cast| cast.values(&scene, p, f64::INFINITY, &mut Reward::default());
    cast.hp = 10;
    let slow = values(&cast).heal;
    cast.speed = 977.;
    let fast = values(&cast).heal;
    assert!(fast > slow);
    assert!((fast - 4493. * 0.8498 * 10.).abs() < 1e-8);
    cast.hp = 80;
    let full = values(&cast).heal;
    assert!(full > 0. && full < fast);
    cast.hp = 99;
    assert!(values(&cast).heal < full);
    cast.hp = 100;
    assert_eq!(values(&cast).heal, 0.);
}

#[test]
fn shield_requires_exposure_before_expiry_or_replacement() {
    let (mut cast, p) = current();
    let scene = Scene::fixture(&[mark(SHIELD, 495, 226)]);
    let reward = cast.reward(&scene, p, 0.);
    assert!(reward.shield_effect > 0. && reward.shield_effect < 0.01);
    assert!((reward.shield - reward.shield_effect * reward.hp_value * 10. * 0.94).abs() < 1e-6);
    let mut trace = Reward::default();
    assert_eq!(cast.values(&scene, p, 0.3, &mut trace).shield, 0.);
    let partial = cast.values(&scene, p, 2., &mut trace).shield;
    assert!(partial > 0. && partial < reward.shield);
    cast.shield = true;
    assert_eq!(cast.reward(&scene, p, 0.).shield, 0.);
}

#[test]
fn magnet_prices_only_additional_in_range_items_once() {
    let (cast, p) = current();
    let magnet = mark(MAGNET, 495, 226);
    let reward = |items: &[Mark]| cast.reward(&Scene::fixture(items), p, 0.);
    assert_eq!(reward(&[magnet]).total(), 0.);
    assert_eq!(reward(&[magnet, mark(GOLD, 1100, 300)]).total(), 0.);
    let miss = mark(GOLD, 572, 303);
    assert_eq!(reward(&[miss]).coins, 0.);
    let pulled = reward(&[magnet, miss]);
    assert!(pulled.magnet_coins > 0.);
    assert_eq!(pulled.magnet_coins, pulled.total());
    assert_eq!(reward(&[magnet, magnet, miss]).coins, pulled.coins);
    let both = reward(&[magnet, mark(GOLD, 533, 226)]);
    assert!(both.gold > 0.94 && both.gold <= 1.);
    assert!((both.total() - both.gold * p.gold).abs() < 1e-8);
    let chocolate = mark(CHOCOLATE, 572, 303);
    assert_eq!(reward(&[chocolate]).heal, 0.);
    let prop = reward(&[magnet, chocolate]);
    assert!(prop.magnet > 0. && prop.magnet == prop.props);
    assert_eq!(reward(&[magnet, mark(GOLD, 500, 573)]).coins, 0.);
}

#[test]
fn fragment_prices_marginal_completion_and_preserved_drain() {
    let (mut cast, p) = current();
    let mut scene = Scene::fixture(&[mark(FRAGMENT, 495, 226)]);
    cast.hp = 15;
    scene.fragments = 0;
    let early = cast.reward(&scene, p, 0.);
    scene.fragments = 3;
    let late = cast.reward(&scene, p, 0.);
    assert!(late.extra_rush > early.extra_rush && early.extra_rush > 0.);
    assert!(late.fragment > late.extra_rush * 0.94 * 14545.);
    for count in [-1, 4] {
        scene.fragments = count;
        assert_eq!(cast.reward(&scene, p, 0.).fragment, 0.);
    }
}

#[test]
fn coast_sweep_and_natural_magnet_reduce_duplicate_credit() {
    let (cast, p) = current();
    let mut no_coast = p;
    no_coast.collection.as_mut().unwrap().coast = false;
    let floor_y = cast.curve.feet_y(cast.curve.seconds).round() as i32;
    let coins = [mark(GOLD, 495, 226), mark(MAGNET, 460, floor_y)];
    let scene = Scene::fixture(&coins);
    let raw = cast.reward(&scene, no_coast, 0.);
    let net = cast.reward(&scene, p, 0.);
    assert!(net.coins < raw.coins && net.coins >= 0.);
    // A mark just outside the ordinary band at the centre crossing
    // can enter it at the front of the body during descent.
    let y = cast.curve.feet_y(cast.elapsed + 0.2).round() as i32 - 80;
    let x = ROOT_X + (0.2 * cast.speed).round() as i32;
    let item = mark(GOLD, x, y);
    let scene = Scene::fixture(&[item, mark(MAGNET, 495, 226)]);
    assert!(cast.reward(&scene, p, 0.).coins < cast.reward(&scene, no_coast, 0.).coins);
}

#[test]
fn reach_stops_at_planned_key_up_for_rope_and_magnet() {
    let (mut cast, p) = current();
    let scene = Scene::fixture(&[mark(GOLD, 533, 226), mark(MAGNET, 533, 265)]);
    let full = cast.reward(&scene, p, 0.);
    assert!(full.coins >= 47.);
    cast.ticks = 3;
    let short = cast.reward(&scene, p, 0.);
    assert_eq!((short.total(), short.magnet_coins), (0., 0.));
}
