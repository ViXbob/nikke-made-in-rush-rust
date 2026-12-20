use super::*;

// Construct a compact detector result without exporting a writable object count.
impl Scene {
    pub(crate) fn fixture(marks: &[Mark]) -> Self {
        let mut scene = Self {
            edge: Edge::default(),
            hp: 80,
            rush: -1,
            fragments: 1,
            metres: 0,
            gold: 0,
            silver: 0,
            legacy_gold: 0,
            legacy_silver: 0,
            total_score: -1,
            training_restart: 0,
            menu: 0,
            count: marks.len() as i32,
            overflow: 0,
            marks: [Mark::default(); 128],
        };
        scene.marks[..marks.len()].copy_from_slice(marks);
        scene
    }
}
