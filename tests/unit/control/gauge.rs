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
