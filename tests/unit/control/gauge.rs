use super::*;

#[test]
fn rush_sweep_cannot_label_a_hit_or_heal_on_duplicates_or_gaps() {
    for (prefix, restored) in [
        (&[7, 30, 54][..], 66),
        (&[7, 30], 37),
        (&[7], 16),
        (&[7, 30, 54], 57),
    ] {
        let mut g = Gauge::default();
        let mut scene = Scene::fixture(&[]);
        scene.hp = restored;
        assert_eq!(g.observe(&scene), Some(restored));
        scene.hp = -1;
        for rush in [5, 13, 64, 99, 84, 0, -1] {
            scene.rush = rush;
            assert_eq!(g.observe(&scene), None);
            assert_eq!(g.entering(), matches!(rush, 5 | 13 | 64 | 99));
        }
        for &hp in prefix.iter().chain([restored].iter()) {
            scene.metres += 1;
            scene.hp = hp;
            assert_eq!(g.observe(&scene), None);
            assert_eq!(g.observe(&scene), None);
        }
        scene.metres += 1;
        assert_eq!(g.observe(&scene), Some(restored));
        scene.hp -= 10;
        assert_eq!(g.observe(&scene), Some(restored - 10));
    }
}

#[test]
fn a_gauge_jump_during_a_wipe_needs_a_new_stable_pair() {
    for jump in [4, 24] {
        let mut gauge = Gauge::default();
        let mut scene = Scene::fixture(&[]);
        scene.rush = 10;
        assert_eq!(gauge.observe(&scene), None);
        scene.rush = -1;
        for hp in [14, jump, -1, jump] {
            scene.metres += 1;
            scene.hp = hp;
            assert_eq!(gauge.observe(&scene), None);
        }
        assert_eq!(gauge.observe(&scene), None);
        scene.metres += 1;
        assert_eq!(gauge.observe(&scene), Some(jump));
        scene.hp = 0;
        assert_eq!(gauge.observe(&scene), Some(0));
    }
}
