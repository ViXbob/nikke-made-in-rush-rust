//! API and command-line checks share a single Cargo integration test binary.
mod cli;
mod decisions;
mod gameplay;
mod hook;
mod phase56;
mod vision;

use rush::vision::{Scene, Size, kind::name};

const SIZE: Size = Size {
    width: 960,
    height: 740,
};

fn point(s: &Scene, kind: i32, x: i32, y: i32, tolerance: i32) {
    let m = s
        .find(kind)
        .unwrap_or_else(|| panic!("missing {}", name(kind)));
    let (u, v) = m.center();
    assert!(
        (u - x).abs() <= tolerance && (v - y).abs() <= tolerance,
        "expected {} at ({x},{y}), got {m:?}",
        name(kind)
    );
}

fn span(s: &Scene, kind: i32, l: i32, r: i32) {
    assert!(
        s.objects()
            .iter()
            .any(|m| m.kind == kind && m.left.abs_diff(l) <= 4 && m.right.abs_diff(r) <= 4),
        "missing {} at {l}..{r}",
        name(kind)
    );
}
